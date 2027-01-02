//! ADR-0169 (t-6003 S3b-3a): the driver of the flows enabled on this node's own board. A pass reads each flow and its run as the board
//! committed them, asks the pure runner ([`agora_core::flow_run::Runner`]) what comes next, and writes the run with the board change it
//! makes in one durable commit ([`super::local_board::flows`]); a notice goes out only after that commit. Facts are read from the
//! committed board, never from events or from what an agent wrote, so a restart misses none.
//!
//! This step drives `take`, `give` (S3b-3b), `wait`, `branch`, `message`, `move`, the block-and-tell of a spent loop or a give-back,
//! `ask` for a Review, `check` (S3b-3c), the end of a run, a spent budget and the expiry. A give after the task was reported gives a
//! review task the flow makes for it (t-6003 Q7(a), ADR-0155's review independence): made first, with the run that names it, then given
//! as the task itself is.
//!
//! A check is written as sent before it leaves (a restart then pauses its run, never sends it again), and goes to this machine's own
//! [`crate::flow_checks::FlowChecks`] with no lock held. Its answer comes back on the check's thread into a queue the next pass reads:
//! the run takes it only for the check it waits on, once; a refusal or a timeout pauses it (t-6003 Q5).
//!
//! A give is made by the daemon's control layer ([`FlowGives`]) outside the board's lock, since a dispatch claims under it; its claim and
//! the run that records it are one durable commit ([`super::local_board::LocalBoards::give_flow_claim`]), so a restart never gives twice.
//! On a machine's own board (t-6003 Q9) "To do" is an open card with no release reason and "Blocked" one given back with a reason.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use agora_core::flow::Flow;
use agora_core::flow_run::{Note, Pause, Phase};
use agora_core::team::{AgentIdentity, KeptFlow};
use agora_core::AgentId;
use agora_mesh::broker::Mesh;
use agora_mesh::flow_drive::{self, waits_on_check, CheckRefusal, Decision, Notice, Reach, StepIn};
use agora_protocol::v1::{self, FlowState};

use super::local_board::flows::{BoardChange, FlowRuntime};
use super::local_board::history::StepsTaken;
use super::{DispatchClaim, MeshServer};

/// How often the driver looks at the flows with nothing to wake it: a wait's `seconds`, the expiry, a card that became ready.
pub(crate) const TICK: std::time::Duration = std::time::Duration::from_secs(1);
/// The most steps one pass takes for one flow, so a busy flow never holds the board's lock for long; the next tick goes on.
const STEPS_PER_PASS: usize = 16;

/// Why a flow's step may not run on this machine now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowHalt {
    /// The machine's `flow` policy is `off` (ADR-0169 decision 6).
    PolicyOff,
    /// The policy reads as off, but only since a moment ago (t-15677): no step runs, and nothing is paused yet.
    PolicyUnsure,
    /// The owner's statement is no longer vouched for here: its signing device was removed or limited, or it was altered.
    Signature,
}

/// The daemon's check of a flow's statement before each step, at a time by this machine's clock. Until it is set, no flow runs.
/// A pinned flow (ADR-0185) is vouched for in the specialist domain: its complete enable is given beside its statement.
pub(crate) type FlowGuard = Box<
    dyn Fn(&v1::FlowStatement, Option<&v1::SpecialistFlowEnable>, u64) -> Result<(), FlowHalt>
        + Send
        + Sync,
>;

/// ADR-0169 decision 3 (t-6003 S3b-3b): a give a flow's step asks for, made by the daemon's control layer outside the board's lock, as
/// a leader's give is (ADR-0155): the machine's `flow` policy, the owner's statement checked again, an agent running now under the
/// identity bound to the slot, `include_skip_permissions`, the give rates, then the dispatch with [`Self::claim`] as its claim.
pub(crate) struct FlowGive<'a> {
    pub(crate) project: &'a str,
    pub(crate) task: &'a str,
    /// The flow's name: the give is by `flow:<name>`, and counted against the rates under it.
    pub(crate) flow: &'a str,
    pub(crate) sha256: [u8; 32],
    pub(crate) team_version: u64,
    pub(crate) expires_at_ms: u64,
    pub(crate) statement: &'a v1::FlowStatement,
    /// The owner's enable when the flow is a pinned one (ADR-0185 step 09c): its statement is vouched for in the specialist domain, and
    /// the pins must hold at the dispatch.
    pub(crate) pins: Option<&'a v1::SpecialistFlowEnable>,
    /// The team's agents of this machine bound to the step's slot, the ones that hold no card first.
    pub(crate) candidates: &'a [AgentIdentity],
    pub(crate) now_ms: u64,
    /// Claims the card for an agent with the run that records the give, in one commit: the dispatch's claim.
    pub(crate) claim:
        &'a mut dyn FnMut(&str, &AgentId) -> Result<DispatchClaim, agora_protocol::Error>,
    /// Set once [`Self::claim`] committed: the give is made, whatever its delivery does, and no other agent is tried.
    pub(crate) claimed: &'a std::cell::Cell<bool>,
}

/// Why a flow's give was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowGiveRefusal {
    /// Not now (no bound agent running, the rates, every agent busy): the run waits and tries again.
    Wait(&'static str),
    /// Not here (the machine's policy, the statement, an agent that skips permissions): the run pauses for the owner.
    Refused(&'static str),
}

/// Who makes a flow's gives: the daemon's control layer, set once.
pub(crate) trait FlowGives: Send + Sync {
    /// The agent the card was given to.
    fn flow_give(&self, give: &mut FlowGive<'_>) -> Result<AgentId, FlowGiveRefusal>;

    /// ADR-0185 step 09c: whether the owner's pins of `project`'s pinned flow hold now, as this node can tell: the team (it writes it) holds
    /// each pinned member's exact specialist revision for that run, and each pinned run runs here. A give or a check of a pinned flow is
    /// made only while they do.
    fn pins_hold(&self, project: &str, enable: &v1::SpecialistFlowEnable) -> bool;

    /// t-15712: whether `agent`, or everything in `project`, is being paused now (ADR-0210): a check starts nothing there.
    fn pausing(&self, _project: &str, _agent: &str) -> bool {
        false
    }

    /// Amendment G decision 3: the agents of `project` that run here and could start on a card now.
    fn free_agents(&self, _project: &str) -> std::collections::BTreeSet<String> {
        Default::default()
    }

    /// ADR-0185 step 10: [`Self::pins_hold`] with the reason told apart: a definite mismatch, or a pinned run just not seen running now.
    fn pins_state(&self, project: &str, enable: &v1::SpecialistFlowEnable) -> PinState {
        if self.pins_hold(project, enable) {
            PinState::Holds
        } else {
            PinState::Moved
        }
    }
}

/// What [`MeshServer::guard_pins`] made of a project this pass, for the answers taken after it (ADR-0185 step 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Guarded {
    /// Nothing pinned is in hand: no pin to look at.
    Free,
    /// The pins were looked at (they held, a pause was written, or a missing run is not yet seen so twice) on the board with this seal.
    At(Option<PinSeal>),
    /// The pins were found stale but the pause was not written (the board moved, or could not be written): not decided this pass.
    Defer,
}

/// Whether the pins of a pinned flow were assessed for an answer about to be taken (ADR-0185 step 10): at the board's seal as it stands
/// now; nothing pinned in hand when they were looked at stands for an assessment only while no run is in hand now (a flow enabled again
/// since is unassessed: its answer waits; a paused or ended run's answer is for its own check to drop); a stale pin whose pause was not
/// written, or no look at all, is not an assessment.
fn answer_assessed(
    guarded: Option<&Guarded>,
    in_hand_now: bool,
    seal_now: Option<PinSeal>,
) -> bool {
    match guarded {
        Some(Guarded::Free) => !in_hand_now,
        Some(Guarded::At(seal)) => *seal == seal_now,
        Some(Guarded::Defer) | None => false,
    }
}

/// How a pinned flow's pins stand (ADR-0185 step 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PinState {
    Holds,
    /// Definitely stale: another run, an assignment changed, the record replaced.
    Moved,
    /// A pinned run is not seen running now and nothing else is stale: it may be starting; stale only once seen so again a pass later.
    Missing,
}

/// ADR-0185 step 09c: what a pin check was made against: the team's version (a specialist's edit or assignment moves it) and the flow
/// record in force. The board's commit that acts on the check (the give's claim, the check's "sent") is made only while the board still
/// stands at this seal, so the pins checked are the pins the commit rests on.
type PinSeal = (u64, [u8; 32]);

/// The pin seal of `project`'s flow `sha256` on `boards` as it stands now (ADR-0169 Amendment D: while that flow is in force).
fn pin_seal(
    boards: &super::local_board::LocalBoards,
    project: &str,
    sha256: &[u8; 32],
) -> Option<PinSeal> {
    boards.flow_by(project, sha256)?;
    Some((boards.team(project).version(), *sha256))
}

/// Whether the board no longer stands at `seal`, for a pinned flow (`pinned`): a pinned decision's pause or commit is made only while the
/// team and the flow record are those the decision was selected under (a pinned decision without a seal is stale).
fn seal_stale(
    boards: &super::local_board::LocalBoards,
    project: &str,
    sha256: &[u8; 32],
    pinned: bool,
    seal: Option<PinSeal>,
) -> bool {
    pinned && (seal.is_none() || pin_seal(boards, project, sha256) != seal)
}

/// t-15855: how long after a leader's notice of a give waiting on plan limits that reached nobody it is tried again (as the hub's).
const SPENT_RETRY_MS: u64 = 60_000;

/// Whether `rt` has a run that is not paused.
fn goes(rt: &FlowRuntime) -> bool {
    rt.run.as_ref().is_some_and(|r| r.paused.is_none())
}

/// ADR-0169 Amendment D (t-11088 b4a): a flow in force, by its project and hash: what the driver keeps of each run apart.
type FlowKey = (String, [u8; 32]);

fn key(project: &str, sha256: &[u8; 32]) -> FlowKey {
    (project.to_string(), *sha256)
}

/// One run of a flow: its project and hash, and the card in hand, empty for the flow with none (Amendment G).
type RunKey = (String, [u8; 32], String);

fn run_key(project: &str, rt: &FlowRuntime) -> RunKey {
    let task = rt.task.clone().unwrap_or_default();
    (project.to_string(), rt.sha256, task)
}

/// The flows the driver has read, by their hash: a flow's bytes never change under one hash, so each is read once. It also keeps
/// which flows it found halted, and why each give waits, so a reason is written once.
#[derive(Default)]
pub(crate) struct FlowCache {
    flows: HashMap<[u8; 32], Option<Arc<Flow>>>,
    halted: HashMap<FlowKey, FlowHalt>,
    waiting: HashMap<RunKey, &'static str>,
    /// t-15855: the cards whose give waits on plan limits that their flow's leader was told of, and when it may be told again (`u64::MAX`:
    /// once it was).
    // The enable's team version and the next attempt. Re-enabling the same
    // flow can name a different leader even though its hash did not change.
    spent_told: HashMap<RunKey, (u64, u64)>,
    /// t-15681: the last thing a run could not write, so a full disk is said once, not each second; forgotten when it writes again.
    unwritten: HashMap<RunKey, String>,
    /// ADR-0185 step 10: when a pinned run was first not seen running, by flow.
    missing: HashMap<FlowKey, (Option<PinSeal>, u64)>,
    /// t-15681: which flows stand still, what the leader was told of it, and the notices still owed.
    standing: agora_mesh::flow_stand::Standing,
    /// t-15712: the reviews that wait before they go to the agent that left them again.
    spaced: agora_mesh::flow_stand::Spaced,
}

impl FlowCache {
    pub(crate) fn slept(&mut self, parted: i64) {
        self.standing.slept(parted);
        for (_, until) in self.spent_told.values_mut() {
            if *until != u64::MAX {
                *until = until.saturating_add_signed(parted);
            }
        }
    }

    /// Why the gives wait, for the tests.
    #[cfg(test)]
    pub(crate) fn why_waiting(&self) -> Vec<&'static str> {
        self.waiting.values().copied().collect()
    }

    /// Whether `line` is new for the run `run` since it last wrote.
    fn unwritten(&mut self, run: RunKey, line: &str) -> bool {
        self.unwritten.insert(run, line.to_string()).as_deref() != Some(line)
    }

    fn of_kept(&mut self, kept: &KeptFlow) -> Option<Arc<Flow>> {
        let (statement, _) = agora_protocol::flow::record_parts(&kept.statement)?;
        self.get(kept.sha256, &statement.flow)
    }

    fn get(&mut self, sha256: [u8; 32], bytes: &[u8]) -> Option<Arc<Flow>> {
        if self.flows.len() > 64 {
            self.flows.clear();
        }
        self.flows
            .entry(sha256)
            .or_insert_with(|| agora_core::flow::parse(bytes).ok().map(Arc::new))
            .clone()
    }
}

/// What a step of a flow came to.
enum Step {
    /// Written, with the notices to send after the commit.
    Wrote(Vec<Notice>),
    /// A give to make outside the board's lock.
    Give(Box<PendingGive>),
    /// A check to write as sent, then send outside the board's lock.
    Check(Box<PendingCheck>),
}

/// A check the driver read under the board's lock.
struct PendingCheck {
    project: String,
    name: String,
    /// The owner's pins when the flow is a pinned one (ADR-0185 step 09c): they must hold when the check is sent.
    pinned: Option<v1::SpecialistFlowEnable>,
    /// What the board stood at when the decision was selected ([`PinSeal`]), for a pinned flow.
    seal: Option<PinSeal>,
    run_id: [u8; 16],
    request: v1::FlowCheckRun,
    /// The flow's runtime as it was read, and with the check recorded as sent.
    before: FlowRuntime,
    after: FlowRuntime,
    /// t-15725: where the work stood when this was decided.
    stood: flow_drive::Stood,
    /// The steps the run passed on its way to the check, for the cards' histories (t-6661), and when.
    taken: Vec<flow_drive::Taken>,
    now_ms: u64,
}

/// A check's answer, for the flow `sha256` of `project` whose run waits on `run_id`.
pub(crate) struct CheckAnswer {
    project: String,
    sha256: [u8; 32],
    run_id: [u8; 16],
    result: Result<v1::FlowCheckResult, agora_protocol::Error>,
}

/// A give the driver read under the board's lock, to be made after it is let go.
struct PendingGive {
    project: String,
    task: String,
    /// The owner's pins when the flow is a pinned one (ADR-0185 step 09c): they must hold when the give is made.
    pinned: Option<v1::SpecialistFlowEnable>,
    /// What the board stood at when the decision was selected ([`PinSeal`]), for a pinned flow.
    seal: Option<PinSeal>,
    statement: v1::FlowStatement,
    sha256: [u8; 32],
    expires_at_ms: u64,
    candidates: Vec<AgentIdentity>,
    note: Option<Note>,
    reopen: bool,
    /// The flow's runtime as it was read, and as it is with the give recorded (its claim revision and agent filled in at the commit).
    before: FlowRuntime,
    after: FlowRuntime,
    /// t-15725: where the work stood when this was decided.
    stood: flow_drive::Stood,
    /// The steps the run passed on its way to the give, for the cards' histories (t-6661), and when.
    taken: Vec<flow_drive::Taken>,
    now_ms: u64,
}

impl MeshServer {
    /// Starts the driver's thread: a pass every [`TICK`] until the mesh server stops or is gone.
    pub(crate) fn spawn_flow_driver(self: &Arc<Self>) -> std::io::Result<()> {
        let me: Weak<Self> = Arc::downgrade(self);
        let stop = Arc::clone(&self.stop);
        std::thread::Builder::new()
            .name("agora-flows".into())
            .spawn(move || {
                let mut cache = FlowCache::default();
                let mut clock = agora_mesh::flow_stand::Awake::default();
                while !stop.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::sleep(TICK);
                    let Some(me) = me.upgrade() else {
                        return;
                    };
                    let now_ms = crate::grants::now_ms();
                    if let Some(parted) = clock.parted(now_ms, agora_platform::awake()) {
                        cache.slept(parted);
                        me.flows_slept(parted);
                    }
                    me.drive_flows(now_ms, &mut cache);
                }
            })
            .map(|_| ())
    }

    #[cfg(test)]
    pub(crate) fn flow_guard_for_test(&self) -> Option<&FlowGuard> {
        self.flow_guard.get()
    }

    /// Sets what each flow's step is checked against (the daemon, once).
    pub(crate) fn set_flow_guard(&self, guard: FlowGuard) {
        let _ = self.flow_guard.set(guard);
    }

    /// Sets who makes a flow's gives (the daemon, once).
    pub(crate) fn set_flow_gives(&self, gives: Arc<dyn FlowGives>) {
        let _ = self.flow_gives.set(gives);
    }

    /// t-15681: this machine slept, or its clock was set, by `parted_ms` since the last pass: the seconds of its own flows' waits do not
    /// count it.
    pub(crate) fn flows_slept(&self, parted_ms: i64) {
        let flows = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            boards.as_ref().map(|b| b.enabled_flows())
        };
        for (project, sha256) in flows.unwrap_or_default() {
            if self.is_shared(&project) {
                continue;
            }
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some(board) = boards.as_mut() else {
                return;
            };
            for before in board
                .runs_by(&project, &sha256)
                .map_or(vec![], |r| r.rows())
            {
                let after = {
                    let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                    before.slept(parted_ms, &mesh, &project)
                };
                let Some(after) = after else {
                    continue;
                };
                if board
                    .write_flow(&self.mesh, &project, &before, after, None)
                    .is_err()
                {
                    crate::log_line!(
                        "flow: {project}: the time asleep counts for a wait (not written)"
                    );
                }
            }
        }
    }

    /// One pass over the flows enabled on this node's board, at `now_ms`. Returns how many steps it wrote.
    ///
    /// Each step takes the board's lock for itself and lets it go (agent-224 on S3b-3a), so a busy flow never holds agents' claims back
    /// for more than one durable write. Lock order, as everywhere in the mesh server: the local boards first, then the broker (`mesh`);
    /// the broker's lock is never held when the boards' is taken.
    pub(crate) fn drive_flows(&self, now_ms: u64, cache: &mut FlowCache) -> usize {
        // ADR-0169 Amendment D (t-11088 b4a): each flow in force in turn, each its own steps a pass.
        let flows = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            match boards.as_ref() {
                Some(board) => board.enabled_flows(),
                None => return 0,
            }
        };
        // ADR-0185 step 10: the pins of every pinned run in hand are looked at first, so an answer already queued for a run whose pins went
        // stale meanwhile finds it paused and is dropped, never branching it.
        let mut guarded: HashMap<FlowKey, Guarded> = HashMap::new();
        for (project, sha256) in &flows {
            if !self.is_shared(project) {
                guarded.insert(
                    key(project, sha256),
                    self.guard_pins(project, sha256, now_ms, cache),
                );
            }
        }
        let mut written = self.take_check_answers(cache, &guarded);
        // t-17166: replay any owed notices left in the sidecar by a node that ended right after a step's commit.
        self.deliver_owed_flow_notices(now_ms);
        for (project, sha256) in flows {
            // A shared project's flow is the hub's (S3d).
            if self.is_shared(&project) {
                continue;
            }
            // Pins found stale whose pause was not written: nothing steps this run until the next pass decides (ADR-0185 step 10).
            if guarded.get(&key(&project, &sha256)) == Some(&Guarded::Defer) {
                continue;
            }
            // Amendment G decision 8: one step of each card in turn, oldest first, so none starves another.
            let mut waits = std::collections::BTreeSet::new();
            for _ in 0..STEPS_PER_PASS {
                let mut stepped = false;
                for card in self.flow_lanes(&project, &sha256, cache) {
                    if waits.contains(&card) {
                        continue;
                    }
                    if self.step_run(&project, &sha256, card.as_deref(), now_ms, cache) {
                        (stepped, written) = (true, written + 1);
                    } else {
                        waits.insert(card);
                    }
                }
                if !stepped {
                    break;
                }
            }
        }
        // ADR-0176: then each flow in force's use, when it changed (at most every 5 s a flow), with no step needed for it. Which
        // projects are shared is read with no board lock held, as above.
        let shared: std::collections::BTreeSet<String> = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            boards
                .as_ref()
                .map(|b| b.flow_projects())
                .unwrap_or_default()
        }
        .into_iter()
        .filter(|project| self.is_shared(project))
        .collect();
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(board) = boards.as_mut() {
            board.tell_uses(now_ms, |project| shared.contains(project));
            self.tell_standing(board, &shared, now_ms, cache);
        }
        written
    }

    /// What a pass steps of `project`'s flow `sha256` ([`agora_mesh::flow_runs::FlowRuns::lanes`]).
    fn flow_lanes(
        &self,
        project: &str,
        sha256: &[u8; 32],
        cache: &mut FlowCache,
    ) -> Vec<Option<String>> {
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some((board, (kept, _))) = boards
            .as_ref()
            .filter(|b| b.has_project(project))
            .and_then(|b| Some((b, b.flow_by(project, sha256)?)))
        else {
            return Vec::new();
        };
        let at_once = cache.of_kept(&kept).map_or(1, |flow| flow.at_once);
        board
            .runs_by(project, sha256)
            .map_or_else(Vec::new, |runs| runs.lanes(at_once))
    }

    /// One step of the run of `card` in `project`'s flow `sha256` (`None`: its take of a next one); whether it wrote.
    fn step_run(
        &self,
        project: &str,
        sha256: &[u8; 32],
        card: Option<&str>,
        now_ms: u64,
        cache: &mut FlowCache,
    ) -> bool {
        match self.flow_step(project, sha256, card, now_ms, cache) {
            Some(Step::Wrote(notices)) => {
                if !notices.is_empty() {
                    self.deliver_owed_flow_notices(now_ms);
                }
                true
            }
            // Made with no lock of the mesh server held (the dispatch takes them).
            Some(Step::Give(give)) => self.give_flow(*give, now_ms, cache),
            Some(Step::Check(check)) => self.send_check(*check, cache),
            None => false,
        }
    }

    /// The agents free for a card of `project` ([`FlowGives::free_agents`]), asked with no lock held; `None` while no flow in force there may
    /// have more than one card: then every flow goes on as before Amendment G.
    fn free_hands(
        &self,
        project: &str,
        cache: &mut FlowCache,
    ) -> Option<std::collections::BTreeSet<String>> {
        let many = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let flows = boards.as_ref()?.runs_of(project);
            flows
                .iter()
                .any(|(kept, _)| cache.of_kept(kept).is_some_and(|flow| flow.at_once > 1))
        };
        many.then(|| {
            let gives = self.flow_gives.get();
            gives.map(|g| g.free_agents(project)).unwrap_or_default()
        })
    }

    /// t-17166: delivers any owed flow notices from the sidecar using `flow_notice_once`, flushes the inbox store durably, and only
    /// then removes the delivered entries from the sidecar. Entries that cannot be delivered yet (e.g. recipient absent) stay in the
    /// sidecar until delivered or expired (`OWED_MS`).
    fn deliver_owed_flow_notices(&self, now_ms: u64) {
        let pending = {
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            boards
                .as_mut()
                .map(|b| b.pending_flow_notices())
                .unwrap_or_default()
        };
        if pending.is_empty() {
            return;
        }
        let mut delivered = Vec::new();
        let mut expired = Vec::new();
        let mut flushed_any = false;
        {
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            for n in pending {
                let to = AgentId::new(&n.to);
                if mesh.flow_notice_once(&to, &n.flow, &n.text, n.at_ms) {
                    flushed_any = true;
                    delivered.push(n.id);
                } else if now_ms.saturating_sub(n.at_ms) >= agora_mesh::flow_stand::OWED_MS {
                    expired.push(n.id);
                }
            }
        }
        let mut to_clear = expired;
        if flushed_any {
            // Leave delivered entries in the sidecar if the inbox write failed so the next pass retries; `flow_notice_once` prevents duplicates.
            if !self.flush_inboxes_checked() {
                to_clear.extend(delivered);
            }
        }
        if to_clear.is_empty() {
            return;
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(board) = boards.as_mut() {
            board.clear_flow_notices(&to_clear);
        }
    }

    /// t-19273: take an unpinned check's answer without running the next step, or
    /// take just one step (including a dispatch), so a claim can be tried in between.
    #[cfg(test)]
    pub(crate) fn take_check_answers_for_test(&self, cache: &mut FlowCache) -> usize {
        self.take_check_answers(cache, &HashMap::new())
    }

    #[cfg(test)]
    pub(crate) fn step_run_for_test(
        &self,
        project: &str,
        sha: &[u8; 32],
        now: u64,
        cache: &mut FlowCache,
    ) -> bool {
        let card = self
            .flow_lanes(project, sha, cache)
            .into_iter()
            .next()
            .flatten();
        self.step_run(project, sha, card.as_deref(), now, cache)
    }

    #[cfg(test)]
    pub(crate) fn step_flow_once_for_test(
        &self,
        project: &str,
        sha256: &[u8; 32],
        now_ms: u64,
        cache: &mut FlowCache,
    ) -> usize {
        let card = self.flow_lanes(project, sha256, cache).into_iter().next();
        let card = card.flatten();
        match self.flow_step(project, sha256, card.as_deref(), now_ms, cache) {
            Some(Step::Wrote(notices)) => notices.len(),
            _ => 0,
        }
    }

    /// The owed notices in the sidecar: to whom, of which flow, the text and its time.
    #[cfg(test)]
    pub(crate) fn pending_flow_notices_for_test(&self) -> Vec<(String, String, String, u64)> {
        self.local_boards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .map(|b| {
                b.pending_flow_notices()
                    .into_iter()
                    .map(|n| (n.to, n.flow, n.text, n.at_ms))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// t-15681: a flow of this machine's own boards that stands still is told to its project's leader once for each cause, and a notice
    /// that reached nobody before is tried again. Writes nothing.
    fn tell_standing(
        &self,
        board: &super::local_board::LocalBoards,
        shared: &std::collections::BTreeSet<String>,
        now_ms: u64,
        cache: &mut FlowCache,
    ) {
        let node = board.writer().to_string();
        let mut in_force: Vec<RunKey> = Vec::new();
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        for project in board.flow_projects() {
            if shared.contains(&project) {
                continue;
            }
            for (kept, runs) in board.runs_of(&project) {
                in_force.push((project.clone(), kept.sha256, String::new()));
                in_force.extend(runs.rows().iter().map(|rt| run_key(&project, rt)));
                let Some((statement, _)) = agora_protocol::flow::record_parts(&kept.statement)
                else {
                    continue;
                };
                let Some(flow) = cache.get(kept.sha256, &statement.flow) else {
                    continue;
                };
                let due =
                    cache
                        .standing
                        .due_of(&project, &flow, &statement, &runs, now_ms, |r, t| {
                            mesh.flow_review_left(&project, r, t)
                        });
                if due.is_empty() {
                    continue;
                }
                let leaders = flow_drive::recipients(
                    &board.team(&project),
                    &statement,
                    &agora_core::flow::MessageTo::Leader,
                    Reach::Machine(&node),
                );
                for (card, text) in due {
                    let sent = leaders
                        .iter()
                        .filter(|l| mesh.flow_notice(&l.agent, &statement.name, &text, now_ms))
                        .count();
                    if sent > 0 || leaders.is_empty() {
                        cache.standing.told(&project, kept.sha256, card.as_deref());
                    }
                }
            }
        }
        cache.standing.retain_flows(|p, sha, card| {
            in_force
                .iter()
                .any(|(q, s, c)| q == p && s == sha && c == card)
        });
        cache.standing.pay(now_ms, |n| {
            mesh.flow_notice(&n.to, &n.flow, &n.text, now_ms)
        });
    }

    /// ADR-0185 step 10: before any step of a pinned flow with a run in hand, the pins are looked at (they ask the supervisor, so with no
    /// board lock held): a run whose pins went stale, at any step (take, give, wait, check, ask, message), is paused (refused) for the
    /// owner, who confirms by enabling the flow again with fresh signed pins, and a check it had running is ended. A definite mismatch
    /// pauses at once; a pinned run merely not seen running pauses only when seen so again a [`TICK`] later (a process starting again
    /// must not stop a healthy run). The pause is written only for the board the pins were looked at ([`PinSeal`]).
    fn guard_pins(
        &self,
        project: &str,
        sha256: &[u8; 32],
        now_ms: u64,
        cache: &mut FlowCache,
    ) -> Guarded {
        let Some(gives) = self.flow_gives.get() else {
            return Guarded::Free;
        };
        let flow = key(project, sha256);
        let (enable, seal) = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some((kept, runs)) = boards
                .as_ref()
                .filter(|b| b.has_project(project))
                .and_then(|b| Some((b.flow_by(project, sha256)?.0, b.runs_by(project, sha256)?)))
            else {
                cache.missing.remove(&flow);
                return Guarded::Free;
            };
            let board = boards.as_ref().filter(|b| b.has_project(project));
            let in_hand = runs.state() == FlowState::Enabled && runs.rows().iter().any(goes);
            let Some(enable) = in_hand
                .then(|| agora_protocol::flow::record_parts(&kept.statement))
                .flatten()
                .and_then(|(_, pinned)| pinned)
            else {
                cache.missing.remove(&flow);
                return Guarded::Free;
            };
            (enable, board.and_then(|b| pin_seal(b, project, sha256)))
        };
        match gives.pins_state(project, &enable) {
            PinState::Holds => {
                cache.missing.remove(&flow);
                return Guarded::At(seal);
            }
            PinState::Missing => {
                // The sighting belongs to the board it was made on: another team version or flow record starts the count again.
                let first = match cache.missing.get(&flow) {
                    Some((on, first)) if *on == seal => *first,
                    _ => {
                        cache.missing.insert(flow.clone(), (seal, now_ms));
                        now_ms
                    }
                };
                if now_ms.saturating_sub(first) < u64::try_from(TICK.as_millis()).unwrap_or(0) {
                    return Guarded::At(seal);
                }
            }
            PinState::Moved => {}
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
            return Guarded::Defer;
        };
        if seal_stale(board, project, sha256, true, seal) {
            return Guarded::Defer;
        }
        let Some(runs) = board.runs_by(project, sha256) else {
            return Guarded::Defer;
        };
        let going: Vec<FlowRuntime> = runs.rows().into_iter().filter(goes).collect();
        if going.is_empty() {
            return Guarded::Defer;
        }
        for before in going {
            let mut paused = before.clone();
            if let Some(run) = paused.run.as_mut() {
                run.paused = Some(Pause::Refused);
            }
            if board
                .write_flow(&self.mesh, project, &before, paused.clone(), None)
                .is_err()
            {
                return Guarded::Defer;
            }
            crate::log_line!(
                "flow: {project}: a pinned flow's pins went stale; the run waits for the owner"
            );
            self.end_left_check(project, &before, &paused);
        }
        cache.missing.remove(&flow);
        Guarded::At(pin_seal(board, project, sha256))
    }

    /// One step of the run of `card` in `project`'s flow `sha256` (`None`: its take of a next one): `Some` when it wrote one or has a give to make, `None` when the flow waits.
    fn flow_step(
        &self,
        project: &str,
        sha256: &[u8; 32],
        card: Option<&str>,
        now_ms: u64,
        cache: &mut FlowCache,
    ) -> Option<Step> {
        let free = self.free_hands(project, cache);
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let board = boards.as_mut().filter(|b| b.has_project(project))?;
        let (kept, _) = board.flow_by(project, sha256)?;
        let before = board.runs_by(project, sha256)?.lane_named(card)?;
        if before.state != FlowState::Enabled {
            return None;
        }
        let (statement, pinned) = agora_protocol::flow::record_parts(&kept.statement)?;
        let flow = cache.get(kept.sha256, &statement.flow)?;
        // Before each step (agent-224 on S3b-3a): the owner's statement still vouched for here and the machine's policy not off. Past
        // its end the runner itself expires the flow. A halt pauses the run in hand, its reason written once; with none in hand the
        // flow takes nothing.
        if now_ms < kept.expires_at_ms {
            // No guard yet (a node still starting): nothing runs and nothing is paused.
            let guard = self.flow_guard.get()?;
            let halt = guard(&statement, pinned.as_ref(), now_ms).err();
            match halt {
                Some(FlowHalt::PolicyUnsure) => return None,
                Some(halt) => {
                    if cache.halted.insert(key(project, sha256), halt) != Some(halt) {
                        crate::log_line!(
                            "flow: {project} {}: halted here ({halt:?})",
                            statement.name
                        );
                    }
                    let mut paused = before.clone();
                    let run = paused.run.as_mut().filter(|r| r.paused.is_none())?;
                    run.paused = Some(Pause::Refused);
                    board
                        .write_flow(&self.mesh, project, &before, paused.clone(), None)
                        .ok()?;
                    self.end_left_check(project, &before, &paused);
                    return Some(Step::Wrote(Vec::new()));
                }
                None => {
                    cache.halted.remove(&key(project, sha256));
                }
            }
        }
        let review_on = !board.without_review(project);
        let team = board.team(project);
        let node = board.writer().to_string();
        let held_elsewhere = board.held_by_flows(project);
        let hands = free.and_then(|free| {
            let all = board.runs_of(project);
            let this = all.iter().find(|(kept, _)| kept.sha256 == *sha256)?;
            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            // A give is made here within its step, so none is on its way.
            let none = std::iter::empty();
            let all = all.iter().map(|(_, runs)| runs);
            Some(flow_drive::Hands::of(
                &mesh,
                project,
                (&this.1, &flow),
                all,
                none,
                free,
            ))
        });
        let step = StepIn {
            project,
            flow: &flow,
            statement: &statement,
            sha256: kept.sha256,
            expires_at_ms: kept.expires_at_ms,
            team: &team,
            review_on,
            reopen_reported: before.task.as_deref().is_some_and(|task| {
                before.run.as_ref().is_some_and(|run| {
                    board.flow_report_is_current(project, task, run.task_claim_revision)
                })
            }),
            claim_revision: before
                .task
                .as_deref()
                .and_then(|task| board.claim_revision(project, task)),
            reach: Reach::Machine(&node),
            now_ms,
            held_elsewhere: &held_elsewhere,
            // This machine's own agents: its sleep is left out of the wait already.
            away_ms: 0,
            hands: hands.as_ref(),
        };
        let mut new_run_id = || {
            let mut id = [0u8; 16];
            ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut id)
                .ok()
                .map(|()| id)
        };
        let mut log = Vec::new();
        // The whole decision under one mesh lock, taken after the board's (the same order): `decide` must stay free of I/O, so this
        // lock is held only for pure work.
        // t-17137: a review given before the update that marks them gets its mark first, in a step of its own.
        let review = before.review_task.as_deref().map(agora_core::TaskId::new);
        let unmarked = review.filter(|id| {
            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            mesh.flow_review_unmarked(id)
        });
        if let Some(review) = unmarked {
            let mut change = |m: &mut Mesh| {
                m.flow_marks_review(&review);
                Ok(())
            };
            let change = Some(&mut change as &mut BoardChange<'_>);
            let written = board.write_flow(&self.mesh, project, &before, before.clone(), change);
            return written.ok().map(|()| Step::Wrote(Vec::new()));
        }
        let decision = {
            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            flow_drive::decide(&step, &before, &mesh, &mut new_run_id, &mut log)
        };
        for line in log {
            crate::log_line!("{line}");
        }
        match decision {
            Decision::Wait => None,
            // The task itself, or its review task: given outside the lock, the run that records it with its claim.
            // Amendment G decision 4: every agent of the slot has a card; also a pinned one, whose pins hold.
            Decision::Give(g) if g.all_busy => {
                if cache.waiting.insert(run_key(project, &before), "busy") != Some("busy") {
                    crate::log_line!(
                        "flow: {project} {}: task {}: the give waits (busy)",
                        statement.name,
                        g.task
                    );
                }
                None
            }
            Decision::Give(g) => Some(Step::Give(Box::new(PendingGive {
                project: project.to_string(),
                task: g.task,
                pinned: pinned.clone(),
                seal: pinned
                    .as_ref()
                    .and_then(|_| pin_seal(board, project, sha256)),
                sha256: kept.sha256,
                expires_at_ms: kept.expires_at_ms,
                statement,
                candidates: g.candidates,
                note: g.note,
                reopen: g.reopen,
                before,
                after: g.after,
                stood: g.stood,
                taken: g.taken,
                now_ms,
            }))),
            Decision::Check(c) => Some(Step::Check(Box::new(PendingCheck {
                project: project.to_string(),
                name: statement.name.clone(),
                pinned: pinned.clone(),
                seal: pinned
                    .as_ref()
                    .and_then(|_| pin_seal(board, project, sha256)),
                run_id: c.run_id,
                request: c.request,
                before,
                after: c.after,
                stood: c.stood,
                taken: c.taken,
                now_ms,
            }))),
            // t-6003 Q7(a): the review task is made first, alone in its commit with the run that names it.
            Decision::MakeReview {
                made,
                task,
                step_id,
            } => {
                let name = statement.name.as_str();
                match board.write_flow_review(&self.mesh, project, &before, made, &task, now_ms) {
                    Ok(review) => {
                        crate::log_line!("flow: {project} {name}: task {task} step {step_id}: review task {review} made");
                        Some(Step::Wrote(Vec::new()))
                    }
                    Err(error) => {
                        let line = format!(
                            "flow: {project} {name}: task {task}: no review task made ({:?})",
                            error.code
                        );
                        if cache.unwritten(run_key(project, &before), &line) {
                            crate::log_line!("{line}");
                        }
                        self.give_refused_here(board, project, before, error.code)
                    }
                }
            }
            Decision::Write(w) => {
                let name = statement.name.as_str();
                let rt = w.runtime;
                let moved = w.set_aside.is_some();
                let mesh = &self.mesh;
                // The steps the run took go into their cards' histories in the same commit (t-6661).
                let steps = StepsTaken {
                    flow: name,
                    taken: &w.taken,
                    now_ms,
                };
                // t-17166: save owed notices durably beside the store before committing, only when this step produces one.
                // A frozen board refuses before writing. Retrying must not stage another copy.
                let staged = if w.notices.is_empty() || board.is_failed() {
                    Vec::new()
                } else {
                    board.stage_flow_notices(project, &before, &rt, &w.notices, now_ms)
                };
                let written = match w.set_aside {
                    Some((task, reason)) => {
                        let p = project.to_string();
                        let mut change = move |m: &mut Mesh| m.flow_set_aside(&p, &task, reason);
                        board.write_flow_taken(
                            mesh,
                            project,
                            &before,
                            rt.clone(),
                            Some(&mut change as &mut BoardChange<'_>),
                            Some(&steps),
                        )
                    }
                    None => board.write_flow_taken(
                        mesh,
                        project,
                        &before,
                        rt.clone(),
                        None,
                        Some(&steps),
                    ),
                };
                match written {
                    Ok(()) => {
                        if !staged.is_empty() {
                            board.mark_flow_notices_committed();
                        }
                        cache.unwritten.remove(&run_key(project, &before));
                        self.end_left_check(project, &before, &rt);
                        // ADR-0169 Amendment B: each message step to the person, told to the hub after the commit.
                        for m in &w.to_person {
                            board.tell_person(project, rt.sha256, &m.task, &m.step_id, now_ms);
                        }
                        Some(Step::Wrote(w.notices))
                    }
                    Err(error) => {
                        if !staged.is_empty() {
                            let ids: Vec<String> = staged.into_iter().map(|n| n.id).collect();
                            // If the board is frozen (`is_failed()`), the write outcome is unknown: hide the notice so the running node
                            // says nothing and the next start's `restore` decides by `flow_digest`. For every other error (including
                            // `BoardNotSaved`), the step definitely did not happen, so remove the entry from the sidecar too.
                            if board.is_failed() {
                                board.forget_flow_notices_in_memory(&ids);
                            } else {
                                board.clear_flow_notices(&ids);
                            }
                        }
                        // The board refused the move (the card was reported or left meanwhile): the run waits for the person, refused,
                        // and the refusal is written alone. A board that cannot be written waits for the next pass.
                        let refused = moved
                            && error.code != agora_protocol::ErrorCode::BoardUnavailable
                            && error.code != agora_protocol::ErrorCode::BoardNotSaved
                            && error.code != agora_protocol::ErrorCode::BoardFull;
                        let line = format!(
                            "flow: {project} {name}: step not written ({:?})",
                            error.code
                        );
                        if cache.unwritten(run_key(project, &before), &line) {
                            crate::log_line!("{line}");
                        }
                        if !refused {
                            return None;
                        }
                        let mut paused = before.clone();
                        if let Some(run) = paused.run.as_mut() {
                            run.paused = Some(Pause::Refused);
                        }
                        board
                            .write_flow(mesh, project, &before, paused, None)
                            .ok()
                            .map(|()| Step::Wrote(Vec::new()))
                    }
                }
            }
        }
    }

    /// ADR-0169 decision 7: a check the run waited on and no longer does (the run paused, ended, or the whole flow did) is ended; its
    /// answer, if one still comes, is dropped.
    fn end_left_check(&self, project: &str, before: &FlowRuntime, after: &FlowRuntime) {
        if waits_on_check(before) && !waits_on_check(after) {
            if let Some(checks) = self.flow_checks.get() {
                // The other cards' checks go on.
                for card in [&before.task, &before.review_task].into_iter().flatten() {
                    checks.end(project, &before.sha256, Some(card));
                }
            }
        }
    }

    /// Writes check `c` as sent, then sends it to this machine's checks, with no lock held. Returns whether it wrote. With no checks
    /// on this node yet, the run waits.
    fn send_check(&self, c: PendingCheck, cache: &mut FlowCache) -> bool {
        let (project, name) = (c.project.as_str(), c.name.as_str());
        let sha256 = c.before.sha256;
        let Some(checks) = self.flow_checks.get().cloned() else {
            if cache.waiting.insert(run_key(project, &c.before), "checks") != Some("checks") {
                crate::log_line!("flow: {project} {name}: the check waits (checks)");
            }
            return false;
        };
        // t-15712: nor while its machine is being paused: the run waits, and the check is made once that is over.
        if self
            .flow_gives
            .get()
            .is_some_and(|gives| gives.pausing(project, &c.request.agent_id))
        {
            if cache.waiting.insert(run_key(project, &c.before), "pausing") != Some("pausing") {
                crate::log_line!("flow: {project} {name}: the check waits (pausing)");
            }
            return false;
        }
        // t-15677: another flow's check of the same agent runs: this one waits for its end, never the owner.
        if checks.agent_busy(&c.request.agent_id) {
            if cache.waiting.insert(run_key(project, &c.before), "busy") != Some("busy") {
                crate::log_line!("flow: {project} {name}: the check waits (busy)");
            }
            return false;
        }
        // Read before the check is written as sent, so a Stop from the commit on is seen when it starts.
        let ends_before = checks.ends_of(&c.request);
        // ADR-0185 step 09c: a pinned flow's check is sent only while the owner's pins hold; otherwise the run waits for the owner.
        if let Some(enable) = &c.pinned {
            let holds = self
                .flow_gives
                .get()
                .is_some_and(|gives| gives.pins_hold(project, enable));
            if !holds {
                crate::log_line!(
                    "flow: {project} {name}: a pinned flow waits at a check for the owner (its pins do not hold)"
                );
                let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
                let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
                    return false;
                };
                if !board.flow_stands(project, &c.before)
                    || seal_stale(board, project, &sha256, true, c.seal)
                {
                    return false;
                }
                let mut paused = c.before.clone();
                let Some(run) = paused.run.as_mut().filter(|r| r.paused.is_none()) else {
                    return false;
                };
                run.paused = Some(Pause::Refused);
                return board
                    .write_flow(&self.mesh, project, &c.before, paused, None)
                    .is_ok();
            }
        }
        {
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
                return false;
            };
            let steps = StepsTaken {
                flow: name,
                taken: &c.taken,
                now_ms: c.now_ms,
            };
            // A pinned check is written as sent only while the board stands as it did when its pins were checked.
            if seal_stale(board, project, &sha256, c.pinned.is_some(), c.seal) {
                return false;
            }
            // The person decided the work since: the next pass reads that, and no check is made of it.
            let stands = {
                let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                c.stood.still(&mesh, project, &c.after)
            };
            if !stands
                || !board.flow_stands(project, &c.before)
                || board
                    .write_flow_taken(&self.mesh, project, &c.before, c.after, None, Some(&steps))
                    .is_err()
            {
                return false;
            }
        }
        cache.waiting.remove(&run_key(project, &c.before));
        crate::log_line!(
            "flow: {project} {name}: task {} step {}: check sent to {}",
            c.request.task_id,
            c.request.step_id,
            c.request.agent_id
        );
        let answers = Arc::clone(&self.flow_answers);
        let (p, run_id) = (c.project.clone(), c.run_id);
        let done: crate::flow_checks::Done = Box::new(move |result| {
            answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(CheckAnswer {
                    project: p,
                    sha256,
                    run_id,
                    result,
                });
        });
        if let Err(error) = checks.start_since(&c.request, ends_before, done) {
            self.flow_answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(CheckAnswer {
                    project: c.project,
                    sha256,
                    run_id,
                    result: Err(error),
                });
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn has_check_answer(&self) -> bool {
        !self
            .flow_answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    /// The checks' answers since the last pass, each taken by its run under the board's lock and written alone: only for the check the
    /// run waits on, once. An outcome moves the run along its branch; a refusal or a timeout pauses it (refused). Returns how many it
    /// wrote.
    fn take_check_answers(
        &self,
        cache: &mut FlowCache,
        guarded: &HashMap<FlowKey, Guarded>,
    ) -> usize {
        let answers =
            std::mem::take(&mut *self.flow_answers.lock().unwrap_or_else(|e| e.into_inner()));
        let mut written = 0;
        // Answers of a pinned run whose pins were not assessed on the board as it stands now wait for the next pass (ADR-0185 step 10).
        let mut later = Vec::new();
        for a in answers {
            let project = a.project.as_str();
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
                continue;
            };
            let runs = board.runs_by(project, &a.sha256);
            let Some(((kept, _), runs)) = board.flow_by(project, &a.sha256).zip(runs) else {
                continue;
            };
            // Of the run that waits on this very check; with none, any, which drops it.
            let mut rows = runs.rows().into_iter();
            let waits = |rt: &FlowRuntime| {
                rt.run.as_ref().is_some_and(
                    |r| matches!(r.phase, Phase::CheckSent { run_id, .. } if run_id == a.run_id),
                )
            };
            let before = rows.find(waits).unwrap_or_else(|| runs.oldest());
            let mut rt = before.clone();
            let pinned = agora_protocol::flow::record_parts(&kept.statement)
                .is_some_and(|(_, pins)| pins.is_some());
            if pinned {
                let in_hand = rt.state == FlowState::Enabled
                    && rt.run.as_ref().is_some_and(|r| r.paused.is_none());
                let assessed = answer_assessed(
                    guarded.get(&key(project, &a.sha256)),
                    in_hand,
                    pin_seal(board, project, &a.sha256),
                );
                if !assessed {
                    later.push(a);
                    continue;
                }
            }
            let answered = agora_protocol::flow::record_parts(&kept.statement)
                .map(|(statement, _)| statement)
                .and_then(|statement| {
                    let flow = cache.get(kept.sha256, &statement.flow)?;
                    let answer = match &a.result {
                        Ok(r) => flow_drive::Checked::Ran {
                            outcome: r.outcome,
                            tail: (!r.output_tail.is_empty()).then(|| r.output_tail.clone()),
                        },
                        // t-15677: it began and has no outcome: paused as a restart of the node pauses it.
                        Err(e) if crate::flow_checks::is_lost(e) => flow_drive::Checked::Lost,
                        Err(e) if e.code == agora_protocol::ErrorCode::FlowCheckTimeout => {
                            flow_drive::Checked::Refused(Some(CheckRefusal::Timeout))
                        }
                        // The node's own word for a check it did not run; any other refusal says only that it was one.
                        Err(e) => flow_drive::Checked::refused(crate::flow_checks::why_refused(e)),
                    };
                    let card = rt.task.clone().and_then(|task| {
                        let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                        mesh.board_task(project, &task).ok()
                    });
                    flow_drive::check_answered(
                        &mut rt,
                        &flow,
                        &statement,
                        kept.expires_at_ms,
                        a.run_id,
                        answer,
                        card.as_ref(),
                        super::now_ms(),
                    )
                    .map(|taken| (statement.name, taken))
                });
            let Some((name, taken)) = answered else {
                crate::log_line!("flow: {project}: a check's answer no run waits on, dropped");
                continue;
            };
            let steps = StepsTaken {
                flow: &name,
                taken: &taken,
                now_ms: super::now_ms(),
            };
            if let Err(error) =
                board.write_flow_taken(&self.mesh, project, &before, rt, None, Some(&steps))
            {
                // A failed write rolled the run back to CheckSent. Recheck the
                // same answer against the live run on the next pass.
                if matches!(
                    error.code,
                    agora_protocol::ErrorCode::BoardUnavailable
                        | agora_protocol::ErrorCode::BoardNotSaved
                ) {
                    later.push(a);
                }
                continue;
            }
            written += 1;
            match a.result {
                Ok(r) => crate::log_line!(
                    "flow: {project} {name}: check answered ({})",
                    if r.outcome { "true" } else { "false" }
                ),
                Err(_)
                    if taken.iter().any(|entry| {
                        matches!(entry.why, agora_mesh::flow_word::StepWord::DecidedBefore)
                    }) =>
                {
                    crate::log_line!(
                        "flow: {project} {name}: the person decided the work during its check"
                    )
                }
                // The code and its parameters (the node's own words, such as `reason`), so the log says which refusal it was.
                Err(error) => crate::log_line!(
                    "flow: {project}: check not run ({:?} {:?}): the run waits for the owner",
                    error.code,
                    error.params
                ),
            }
        }
        if !later.is_empty() {
            self.flow_answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend(later);
        }
        written
    }

    /// A review task the board would not make for a give: a board that cannot be written waits for the next pass; any other refusal
    /// pauses the run (refused), written alone.
    fn give_refused_here(
        &self,
        board: &mut super::local_board::LocalBoards,
        project: &str,
        before: FlowRuntime,
        code: agora_protocol::ErrorCode,
    ) -> Option<Step> {
        use agora_protocol::ErrorCode;
        if matches!(
            code,
            ErrorCode::BoardUnavailable
                | ErrorCode::BoardNotSaved
                | ErrorCode::BoardFull
                | ErrorCode::FlowNotEnabled
        ) {
            return None;
        }
        let mut paused = before.clone();
        paused.run.as_mut()?.paused = Some(Pause::Refused);
        board
            .write_flow(&self.mesh, project, &before, paused, None)
            .ok()
            .map(|()| Step::Wrote(Vec::new()))
    }

    /// Whether an agent of the give's slot, on this machine, may take its card by the board's rules.
    fn another_may_claim(&self, g: &PendingGive) -> bool {
        let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        g.candidates
            .iter()
            .any(|c| mesh.check_task_claim(&c.agent, &g.task).is_ok())
    }

    /// Whether the work of the give `g` still stands as when it was decided (t-15725).
    fn work_stands(&self, g: &PendingGive) -> bool {
        let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        g.stood.still(&mesh, &g.project, &g.after)
    }

    /// Makes the give `g` read under the board's lock: through the daemon's [`FlowGives`], with [`Self::flow_give_claim`] as its claim.
    /// Returns whether it wrote: the claim with the run, or the run paused because the give was refused here. A give that waits is
    /// tried again at the next pass, its reason logged once.
    fn give_flow(&self, g: PendingGive, now_ms: u64, cache: &mut FlowCache) -> bool {
        let name = g.statement.name.as_str();
        let project = g.project.as_str();
        // t-15712: the agent that left this review without a word is not asked again yet; another one of the slot is.
        let mut candidates = g.candidates.clone();
        if cache.spaced.holds(project, g.sha256, &g.after, now_ms) {
            candidates.retain(|i| g.before.given_agent.as_deref() != Some(i.agent.as_str()));
        }
        let refusal = match self.flow_gives.get() {
            None => FlowGiveRefusal::Wait("starting"),
            Some(_) if candidates.is_empty() && !g.candidates.is_empty() => {
                FlowGiveRefusal::Wait("again")
            }
            // ADR-0185 step 09c: a pinned flow gives only while the owner's pins hold; a stale pin waits for the owner, who confirms by
            // enabling the flow again with fresh pins (no other agent is ever given the card in its place).
            Some(gives)
                if g.pinned
                    .as_ref()
                    .is_some_and(|e| !gives.pins_hold(project, e)) =>
            {
                FlowGiveRefusal::Refused("pins")
            }
            Some(gives) => {
                let claimed = std::cell::Cell::new(false);
                let mut last_claim: Option<agora_protocol::Error> = None;
                let mut claim = |_: &str, agent: &AgentId| {
                    let r = self.flow_give_claim(&g, agent);
                    match &r {
                        Ok(_) => claimed.set(true),
                        Err(e) => last_claim = Some(e.clone()),
                    }
                    r
                };
                let given = gives.flow_give(&mut FlowGive {
                    project,
                    task: &g.task,
                    flow: name,
                    sha256: g.sha256,
                    team_version: g.statement.team_version,
                    expires_at_ms: g.expires_at_ms,
                    statement: &g.statement,
                    pins: g.pinned.as_ref(),
                    candidates: &candidates,
                    now_ms,
                    claim: &mut claim,
                    claimed: &claimed,
                });
                if claimed.get() {
                    cache.waiting.remove(&run_key(project, &g.before));
                    cache
                        .spent_told
                        .remove(&(project.to_string(), g.sha256, g.task.clone()));
                    match given {
                        Ok(agent) => crate::log_line!(
                            "flow: {project} {name}: task {} given to {}",
                            g.task,
                            agent.as_str()
                        ),
                        // The dispatch gives a card that did not reach its agent back; the run reads it so.
                        Err(_) => crate::log_line!(
                            "flow: {project} {name}: task {}: given, not delivered",
                            g.task
                        ),
                    }
                    return true;
                }
                match (given, last_claim.map(|e| e.code)) {
                    // The flow moved on meanwhile (stopped, replaced, another step): read again at the next pass.
                    (_, Some(agora_protocol::ErrorCode::FlowNotEnabled)) => return false,
                    // The person decided the work since, which closed its review card (t-15781): no refusal of the card, read again too.
                    (_, Some(_)) if !self.work_stands(&g) => return false,
                    (_, Some(agora_protocol::ErrorCode::BoardUnavailable))
                    | (_, Some(agora_protocol::ErrorCode::BoardNotSaved))
                    | (_, Some(agora_protocol::ErrorCode::BoardFull)) => {
                        FlowGiveRefusal::Wait("board")
                    }
                    (_, Some(agora_protocol::ErrorCode::MeshRecipientUnknown)) => {
                        FlowGiveRefusal::Wait("agent")
                    }
                    // t-15855: the same, with every other agent of the slot at its plan limit.
                    (Err(FlowGiveRefusal::Wait("plan_limit")), Some(_))
                        if self.another_may_claim(&g) =>
                    {
                        FlowGiveRefusal::Wait("plan_limit")
                    }
                    // t-15712: the board refused the ones that were free (the work's own author among them), while another agent of the
                    // slot could take the card and is busy or not running now: the give waits for that one.
                    (_, Some(_)) if self.another_may_claim(&g) => FlowGiveRefusal::Wait("busy"),
                    // The board refused the claim (the card is not open, it waits on another, no agent of the slot may review it).
                    (_, Some(_)) => FlowGiveRefusal::Refused("board"),
                    (Err(refusal), None) => refusal,
                    (Ok(_), None) => FlowGiveRefusal::Wait("agent"),
                }
            }
        };
        match refusal {
            FlowGiveRefusal::Wait(why) => {
                // As on the hub: while the agent that left the card is not asked yet, the give waits for that one, and the leader hears
                // nothing of plans.
                let why = match why {
                    "plan_limit" if candidates.len() < g.candidates.len() => "again",
                    "plan_limit" => {
                        self.tell_spent(&g, now_ms, cache);
                        why
                    }
                    _ => why,
                };
                if cache.waiting.insert(run_key(project, &g.before), why) != Some(why) {
                    crate::log_line!(
                        "flow: {project} {name}: task {}: the give waits ({why})",
                        g.task
                    );
                }
                false
            }
            FlowGiveRefusal::Refused(why) => {
                cache.waiting.remove(&run_key(project, &g.before));
                crate::log_line!(
                    "flow: {project} {name}: task {}: the give was refused here ({why})",
                    g.task
                );
                let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
                let Some(board) = boards.as_mut().filter(|b| b.has_project(project)) else {
                    return false;
                };
                if !board.flow_stands(project, &g.before)
                    || seal_stale(board, project, &g.sha256, g.pinned.is_some(), g.seal)
                {
                    return false;
                }
                let mut paused = g.before.clone();
                let Some(run) = paused.run.as_mut() else {
                    return false;
                };
                run.paused = Some(Pause::Refused);
                paused.refused_why = matches!(why, "policy" | "skip_permissions")
                    .then_some(CheckRefusal::NotAllowed);
                board
                    .write_flow(&self.mesh, project, &g.before, paused, None)
                    .is_ok()
            }
        }
    }

    /// t-15855: tells the leader on this machine that `g`'s give waits on plan limits, once for the card and in the hub's words; with no
    /// leader reached it is tried again [`SPENT_RETRY_MS`] later.
    fn tell_spent(&self, g: &PendingGive, now_ms: u64, cache: &mut FlowCache) {
        let card = (g.project.clone(), g.sha256, g.task.clone());
        let version = g.statement.team_version;
        if cache
            .spent_told
            .get(&card)
            .is_some_and(|&(enable, until)| enable == version && now_ms < until)
        {
            return;
        }
        let leaders = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let Some(board) = boards.as_ref() else {
                return;
            };
            flow_drive::recipients(
                &board.team(&g.project),
                &g.statement,
                &agora_core::flow::MessageTo::Leader,
                Reach::Machine(board.writer()),
            )
        };
        let text = flow_drive::spent_notice(&g.task);
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let mut went = false;
        for leader in leaders {
            went |= mesh.flow_notice(&leader.agent, &g.statement.name, &text, now_ms);
        }
        let again = if went {
            u64::MAX
        } else {
            now_ms.saturating_add(SPENT_RETRY_MS)
        };
        cache.spent_told.insert(card, (version, again));
    }

    /// t-15701: `given`, a flow's give on this node's own board at `at`, never reached its agent because the node ended: its card is open
    /// again and the flow's run stands at that give again, in one commit, so the flow gives it once more. `false`, with nothing written,
    /// when the run moved on, or (`counted`) gave this card again too often: the card is then given back as any other.
    pub(super) fn undo_untyped_give(
        &self,
        given: &crate::task_dispatch::Given,
        at: &crate::task_dispatch::kept::FlowStep,
        counted: bool,
    ) -> bool {
        let (Some(anchor), Some(sha256)) =
            (&given.anchor, given.leader.as_ref().and_then(|t| t.flow))
        else {
            return false;
        };
        let (project, task) = (anchor.project.as_str(), given.task_id.as_str());
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            return false;
        };
        let run = board.runs_by(project, &sha256);
        let run = run.and_then(|runs| runs.lane_of(task));
        let Some(((kept, _), before)) = board.flow_by(project, &sha256).zip(run) else {
            return false;
        };
        if !board.assignment_is_current(task, anchor.revision)
            || before.given_agent.as_deref() != Some(given.agent.as_str())
            || (before.task.as_deref() != Some(task) && before.review_task.as_deref() != Some(task))
        {
            return false;
        }
        let Some((statement, _)) = agora_protocol::flow::record_parts(&kept.statement) else {
            return false;
        };
        let Ok(flow) = agora_core::flow::parse(&statement.flow) else {
            return false;
        };
        let mut after = before.clone();
        after.given_agent = None;
        let Some(run) = after.run.as_mut() else {
            return false;
        };
        // Counted before the commit below: one that fails has spent a count, and the card is then given back once sooner.
        if !run.undelivered(&flow, at.step, at.text, at.tail)
            || (counted && !self.dispatches().kept.once_more(&sha256, task))
        {
            return false;
        }
        let taken = [flow_drive::Taken {
            task: task.to_owned(),
            step_id: flow.steps[at.step].id.clone(),
            why: agora_mesh::flow_word::StepWord::NotDelivered,
            went_back: run.loop_count,
        }];
        let steps = StepsTaken {
            flow: &statement.name,
            taken: &taken,
            now_ms: crate::grants::now_ms(),
        };
        let edit = super::local_board::AnchorEdit::Restore {
            task: task.to_owned(),
            previous: anchor.previous.clone(),
        };
        let released = board.give_flow_claim(
            &self.mesh,
            project,
            &before,
            after,
            Some(&edit),
            Some(&steps),
            |m| Ok(m.task_release(&given.agent, task)),
        );
        if let Err(e) = &released {
            crate::log_line!(
                "flow: {project}: task {task}: not put back at its give ({})",
                e.code.as_str()
            );
        }
        released.is_ok()
    }

    /// The claim of a flow's give of card `g.task` for `agent`, as [`Self::dispatch_claim_bound`] makes one on this node's own board
    /// (the same anchor and checks), with the run that records the give in the same commit.
    fn flow_give_claim(
        &self,
        g: &PendingGive,
        agent: &AgentId,
    ) -> Result<DispatchClaim, agora_protocol::Error> {
        let (project, task) = (g.project.as_str(), g.task.as_str());
        let limits = {
            let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            if m.agent_info(agent).is_none_or(|a| a.project != project) {
                return Err(agora_mesh::broker::MeshError::RecipientUnknown(
                    agent.as_str().to_string(),
                )
                .to_error(&m.limits()));
            }
            if !m.durable_board(project) {
                return Err(super::board_unavailable(project));
            }
            if !g.reopen {
                m.check_task_claim(agent, task)
                    .map_err(|e| e.to_error(&m.limits()))?;
            }
            m.limits()
        };
        let anchor = self.take_next.capture_task_anchor(agent, project);
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(boards) = boards.as_mut() else {
            return Err(super::board_unavailable(project));
        };
        if !boards.project_writable(project) {
            return Err(super::board_unavailable(project));
        }
        // ADR-0185 step 09c: a pinned give commits only while the board still stands as it did when the pins were checked (the team
        // and the flow record); otherwise the run reads the flow again at the next pass, which checks the pins afresh.
        let stands = {
            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            g.stood.still(&mesh, project, &g.after)
        };
        // t-15725: the same when the person decided the work since this give was: the next pass reads that, and nobody gets a card for it.
        // t-15866: and the owner started the same flow again, after a Stop or without one: the run may stand as it did, but the statement
        // this give was read from, with its roles and its end, is not the one in force.
        let in_force = boards
            .flow_by(project, &g.sha256)
            .is_some_and(|(kept, _)| kept.version == g.statement.team_version);
        if !in_force
            || !stands
            || seal_stale(boards, project, &g.sha256, g.pinned.is_some(), g.seal)
        {
            return Err(agora_protocol::Error::new(
                agora_protocol::ErrorCode::FlowNotEnabled,
            ));
        }
        if g.reopen
            && !g.before.run.as_ref().is_some_and(|run| {
                boards.flow_report_is_current(project, task, run.task_claim_revision)
            })
        {
            return Err(
                agora_mesh::broker::MeshError::TaskNotOpen(task.to_owned()).to_error(&limits)
            );
        }
        let anchor = anchor.filter(|a| self.take_next.task_anchor_is_current(agent, a));
        let edit = super::local_board::AnchorEdit::Assign {
            task: task.to_owned(),
            owner: agent.clone(),
            anchor,
        };
        let (revision, previous) = boards.previous_assignment(task);
        let mut after = g.after.clone();
        after.given_agent = Some(agent.as_str().to_string());
        let note = g.note.as_ref().and_then(|n| n.text.as_deref());
        let tail = g.note.as_ref().and_then(|n| n.tail.as_deref());
        let steps = StepsTaken {
            flow: &g.statement.name,
            taken: &g.taken,
            now_ms: g.now_ms,
        };
        // t-17069: work the person returned after its review was refused begins a new run, which knows no review yet.
        let new_run = g.before.review_task.is_none()
            && boards.flow_had_it_last(task, &g.statement.name, &g.taken);
        let prompt = boards.give_flow_claim(
            &self.mesh,
            project,
            &g.before,
            after,
            Some(&edit),
            Some(&steps),
            |m| {
                if g.reopen && m.review_enabled(project) {
                    let report = g.before.run.as_ref().map_or(0, |run| run.report);
                    m.flow_send_back(project, task, report, &g.statement.name, g.now_ms)
                        .map_err(|e| e.to_error(&limits))?;
                } else if g.reopen {
                    m.edit_board(
                        project,
                        "flow",
                        v1::board_edit::Edit::Reopen(v1::BoardTaskReopen {
                            task_id: task.to_owned(),
                            stage: v1::TaskStage::Todo as i32,
                        }),
                        g.now_ms,
                    )?;
                }
                // t-15676: work a reviewer gave back goes to its holder with the reviewer's reason, and that review is closed with
                // it: the next report gets a review task of its own.
                let left = new_run
                    .then(|| m.flow_left_review(project, task).map(str::to_owned))
                    .flatten();
                let refused = g
                    .before
                    .review_task
                    .as_deref()
                    .or(left.as_deref())
                    .and_then(|r| Some((r, m.flow_refused_review(project, r, task)?)));
                let prompt = m
                    .flow_dispatch(
                        project,
                        agent,
                        task,
                        note,
                        tail,
                        refused.as_ref().map(|(r, why)| (*r, why.as_str())),
                    )
                    .map_err(|e| e.to_error(&limits))?;
                if let Some((review, _)) = refused {
                    // The work goes back all the same; a review that cannot be closed stays on the board.
                    if let Err(e) = m.edit_board(
                        project,
                        "flow",
                        v1::board_edit::Edit::Archive(v1::BoardTaskArchive {
                            task_id: review.to_owned(),
                            archived: true,
                        }),
                        g.now_ms,
                    ) {
                        crate::log_line!(
                            "flow: {project}: review {review} not closed ({:?})",
                            e.code
                        );
                    }
                }
                Ok(prompt)
            },
        )?;
        // t-15701: should this node end before the prompt is typed, its next start puts the run back at this give.
        if let Some(run) = &g.after.run {
            let step = crate::task_dispatch::kept::FlowStep {
                step: run.step,
                text: note.is_some(),
                tail: tail.is_some(),
            };
            self.dispatches().kept.gave(task, revision, step);
        }
        Ok(DispatchClaim {
            prompt,
            shared: false,
            anchor: Some(crate::task_dispatch::DispatchAnchor {
                project: project.to_owned(),
                revision,
                previous,
            }),
            asked: None,
        })
    }
}

#[cfg(test)]
impl MeshServer {
    /// What the runs of `project`'s flows know of the report they went on from.
    pub(crate) fn said_of_reports_for_test(&self, project: &str) -> Vec<String> {
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        boards
            .as_ref()
            .map(|b| b.said_of_reports(project))
            .unwrap_or_default()
    }

    /// The flow run on card `task`, as the window gets it.
    pub(crate) fn card_run_for_test(&self, task: &str) -> Option<v1::TaskFlowRun> {
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        boards.as_ref()?.flow_runs_now().remove(task)
    }

    /// A change to `project`'s cards through the board's own commit, as an agent's tool call makes one.
    pub(crate) fn board_change_for_test<T>(
        &self,
        project: &str,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        match boards.as_mut() {
            Some(board) => board.mutate(&self.mesh, project, change),
            None => Err(super::board_unavailable(project)),
        }
    }

    /// A card handed on as the `handoff` tool does it on this board: the new claim gets its number in the same commit.
    pub(crate) fn board_handoff_for_test(
        &self,
        project: &str,
        from: &str,
        to: &str,
        task: &str,
    ) -> Result<(), agora_protocol::Error> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            return Err(super::board_unavailable(project));
        };
        let from = AgentId::new(from);
        let edit = super::local_board::AnchorEdit::Assign {
            task: task.to_owned(),
            owner: AgentId::new(to),
            anchor: None,
        };
        board.mutate_handoff(&self.mesh, project, &from, Some(&edit), |m| {
            let limits = m.limits();
            m.handoff(&from, to, Some(task), "yours", &[], crate::grants::now_ms())
                .map(|_| ())
                .map_err(|e| e.to_error(&limits))
        })
    }

    /// Whether a flow of the machine's own board is about to give card `task`.
    pub(crate) fn flow_gives_next_for_test(&self, project: &str, task: &str) -> bool {
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        boards
            .as_ref()
            .is_some_and(|b| b.flow_gives_next(&self.mesh, project, task))
    }

    /// Moves an enabled flow of the machine's own board to `state`, as its runner would (a spent budget); `false` if none moved.
    pub(crate) fn set_flow_state_for_test(
        &self,
        project: &str,
        sha256: &[u8],
        state: FlowState,
    ) -> bool {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        boards.as_mut().is_some_and(|board| {
            matches!(
                board.set_flow_state(&self.mesh, project, sha256, state),
                Ok(true)
            )
        })
    }

    /// The flows the board would tell the hub now (`full`: as when it is told everything again).
    pub(crate) fn board_flows_for_test(&self, full: bool) -> Vec<v1::FlowChanged> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            return Vec::new();
        };
        board
            .take_public_events(full)
            .into_iter()
            .filter_map(|body| match body {
                agora_protocol::v1::event::Body::FlowChanged(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    /// ADR-0176: the flows' changes and uses the board would tell the hub now, in order (`full`: as when it is told everything again).
    pub(crate) fn board_flow_events_for_test(
        &self,
        full: bool,
    ) -> Vec<agora_protocol::v1::event::Body> {
        use agora_protocol::v1::event::Body;
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            return Vec::new();
        };
        board
            .take_public_events(full)
            .into_iter()
            .filter(|body| {
                matches!(
                    body,
                    Body::FlowChanged(_) | Body::FlowUseChanged(_) | Body::FlowPersonMessage(_)
                )
            })
            .collect()
    }

    /// The cards the board would send the hub now (`full`: all of them; else those changed since the last call).
    pub(crate) fn board_rows_for_test(&self, full: bool) -> Vec<v1::LocalTaskBoardRow> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            return Vec::new();
        };
        board
            .take_public_events(full)
            .into_iter()
            .filter_map(|body| match body {
                agora_protocol::v1::event::Body::LocalTaskBoardChanged(c) => match c.task {
                    Some(agora_protocol::v1::local_task_board_changed::Task::Upsert(row)) => {
                        Some(row)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod answer_tests {
    use super::*;

    #[test]
    fn an_answer_is_taken_only_for_pins_assessed_on_the_board_as_it_stands() {
        let seal = |v| Some((v, [0; 32]));
        // Looked at and held, on the same board: taken; the board moved since: waits.
        assert!(answer_assessed(Some(&Guarded::At(seal(1))), true, seal(1)));
        assert!(!answer_assessed(Some(&Guarded::At(seal(1))), true, seal(2)));
        // Stale without the pause written, or not looked at: waits.
        assert!(!answer_assessed(Some(&Guarded::Defer), false, seal(1)));
        assert!(!answer_assessed(None, false, seal(1)));
        // Nothing pinned in hand then: a run in hand now (enabled again since) waits; none in hand is for the check to drop.
        assert!(!answer_assessed(Some(&Guarded::Free), true, seal(1)));
        assert!(answer_assessed(Some(&Guarded::Free), false, seal(1)));
    }
}
