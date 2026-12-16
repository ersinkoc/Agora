//! t-6088 B3b: a restart after a crash in three steps, as a start and a resume. The supervision tick plans it under the supervisor's
//! lock ([`Supervisor::restart`], [`Supervisor::restart_adapter`]: every check of a launch, its plan); the node's loop starts its
//! process without the lock ([`RestartStep::spawn`]: a terminal agent's program, or an adapter with its handshake) and gives it to the
//! agent under the lock again ([`Supervisor::put_back_restart`]). A `tick` of its own (the tests) runs the three in one go, as before.
//!
//! While its process starts, the agent's entry is listed, neither running nor waiting to restart: the tick does not restart it again,
//! a resume of it is refused, its mesh connections and reports wait for the put-back, and a stop waits for the put-back (bounded),
//! as for a resume (B3a). A stop past that bound, a forget or the node's stop meanwhile leave the new process to be ended instead.

use super::start::{Spawned, SpawnedWhat, StartSlot, StartingMark};
use super::*;

/// What a terminal agent's restart does once its process started ([`Supervisor::restarted_terminal`]).
pub(super) struct RestartedTerminal {
    pub(super) extras: Box<Extras>,
    pub(super) native: bool,
    pub(super) fresh: Option<String>,
    pub(super) kept_launch: bool,
    pub(super) kept_shared: bool,
    pub(super) from_nothing: bool,
}

pub(super) enum RestartWhat {
    Terminal {
        plan: Option<SpawnPlan>,
        /// The selected folder, held again (F1020).
        folder: Option<agora_platform::HeldFolder>,
        after: RestartedTerminal,
    },
    Adapter {
        plan: Option<AdapterPlan>,
        kept_launch: bool,
        skip_policy: SkipPermissions,
    },
}

/// t-6088 B3b: a restart planned by the tick, its process to start without the lock.
pub(crate) struct RestartStep {
    id: AgentId,
    what: RestartWhat,
    spawning: Arc<std::sync::atomic::AtomicUsize>,
    hook: Option<Arc<dyn Fn() + Send + Sync>>,
    _starting: StartingMark,
    /// Its place among the node's limits until the put-back (its entry counts as running only then).
    _slot: StartSlot,
}

impl RestartStep {
    /// Starts the restarted process, without the supervisor's lock. [`Supervisor::shutdown`] waits for it, as for a start's.
    pub(crate) fn spawn(&mut self) -> Result<Spawned, SupervisorError> {
        let _spawning = StartSlot::take(&self.spawning);
        let twice = || SupervisorError::Spawn("spawned twice".into());
        let spawned = match &mut self.what {
            RestartWhat::Terminal { plan, folder, .. } => plan
                .take()
                .ok_or_else(twice)
                .and_then(|p| p.spawn(folder.as_ref()))
                .map(|t| Spawned(SpawnedWhat::Terminal(Box::new(t)))),
            RestartWhat::Adapter { plan, .. } => plan
                .take()
                .ok_or_else(twice)
                .and_then(AdapterPlan::start)
                .map(|l| Spawned(SpawnedWhat::Adapter(Box::new(l)))),
        };
        if let Some(hook) = &self.hook {
            hook();
        }
        spawned
    }
}

impl Supervisor {
    /// t-6088 B3b (the node): the tick leaves the restarts it planned to the caller ([`Self::take_restarts`]), who starts them with the
    /// lock let go and puts them back ([`Self::put_back_restart`]). Off (the default, a `tick` of its own) they run in the tick.
    pub fn set_defer_restarts(&mut self, on: bool) {
        self.defer_restarts = on;
    }

    /// t-6088 B3b: the restarts the last tick planned, to start without the lock and put back.
    pub(crate) fn take_restarts(&mut self) -> Vec<RestartStep> {
        std::mem::take(&mut self.restarts_due)
    }

    pub(super) fn restart_step(&mut self, id: &AgentId, what: RestartWhat) -> RestartStep {
        RestartStep {
            _starting: StartingMark::take(&self.starting_agents, id),
            _slot: StartSlot::take(&self.pending_starts),
            id: id.clone(),
            what,
            spawning: Arc::clone(&self.spawning),
            hook: self.spawn_hook.clone(),
        }
    }

    /// The restart planned: left to the node's loop ([`Self::set_defer_restarts`]), or started and put back here, under the lock.
    pub(super) fn restart_now_or_later(
        &mut self,
        mut step: RestartStep,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
    ) {
        if self.defer_restarts {
            self.restarts_due.push(step);
            return;
        }
        let spawned = step.spawn();
        if let Some(left) = self.put_back_restart(step, spawned, now, events) {
            left.end();
        }
    }

    /// t-6088 B3b, a restart's last step, under the lock: the process `spawned` without it is given to the agent, as the restart did
    /// after its launch (a failure counts and backs off like a crash). What may have changed meanwhile: the node began to stop, the
    /// restart was cancelled (a stop that did not wait, [`Self::cancel_starting`]), or the agent is gone (a forget). Then the process is
    /// returned, to end once the lock is let go ([`Spawned::end`]), and the agent is left as that left it.
    pub(crate) fn put_back_restart(
        &mut self,
        step: RestartStep,
        spawned: Result<Spawned, SupervisorError>,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
    ) -> Option<Spawned> {
        let RestartStep {
            id,
            what,
            _starting,
            _slot,
            ..
        } = step;
        let cancelled = self.cancelled_starts.remove(&id);
        let gone = match &what {
            RestartWhat::Terminal { .. } => !self.agents.contains_key(&id),
            RestartWhat::Adapter { .. } => !self.adapters.contains_key(&id),
        };
        if self.shut_down || cancelled || gone {
            return spawned.ok();
        }
        match (what, spawned) {
            (RestartWhat::Terminal { after, .. }, Ok(Spawned(SpawnedWhat::Terminal(t)))) => {
                self.restarted_terminal(&id, Ok(*t), after, now, events)
            }
            (RestartWhat::Terminal { after, .. }, Err(e)) => {
                self.restarted_terminal(&id, Err(e), after, now, events)
            }
            (
                RestartWhat::Adapter {
                    kept_launch,
                    skip_policy,
                    ..
                },
                Ok(Spawned(SpawnedWhat::Adapter(l))),
            ) => self.restarted_adapter(&id, Ok(*l), kept_launch, skip_policy, now, events),
            (
                RestartWhat::Adapter {
                    kept_launch,
                    skip_policy,
                    ..
                },
                Err(e),
            ) => self.restarted_adapter(&id, Err(e), kept_launch, skip_policy, now, events),
            // A step starts what it planned: a terminal for a terminal agent, an adapter for an adapter agent.
            (_, Ok(other)) => return Some(other),
        }
        // The agent runs (or waits for its next attempt) now: its slot and its mark are let go under this lock.
        drop(_slot);
        drop(_starting);
        None
    }
}
