//! t-6088 B3b: a restart after a crash in three steps, as a start and a resume. The supervision tick plans it under the supervisor's
//! lock ([`Supervisor::restart`], [`Supervisor::restart_adapter`]: every check of a launch, its plan); the node's loop starts its
//! process without the lock ([`RestartStep::spawn`]: a terminal agent's program, or an adapter with its handshake) and gives it to the
//! agent under the lock again ([`Supervisor::put_back_restart`]). A `tick` of its own (the tests) runs the three in one go, as before.
//! t-13901: before the plan, which reads the agent's folder under the lock, the folder is looked at on a thread of its own
//! ([`Supervisor::look_at_folder`]), and the loop starts each restart on a thread of its own ([`Restarts`]).
//!
//! While its process starts, the agent's entry is listed, neither running nor waiting to restart: the tick does not restart it again,
//! a resume of it is refused, its mesh connections and reports wait for the put-back, and a stop waits for the put-back (bounded),
//! as for a resume (B3a). A stop past that bound, a forget or the node's stop meanwhile leave the new process to be ended instead.

use super::start::{Spawned, SpawnedWhat, StartSlot, StartingMark};
use super::*;
use std::sync::mpsc;
use std::sync::Condvar;

/// How long the tick that begins a look waits for it, under the lock: a folder that is there answers well within it.
const LOOK_NOW: Duration = Duration::from_millis(5);
/// How long an agent's folder may take to answer over the next ticks before the restart counts as failed (tried again as any is).
const LOOK_WAIT: Duration = Duration::from_secs(1);
/// How many restarts are started at once; the others wait their turn. Agents that all end together (their holder died) do not all load
/// at once.
const STARTS_AT_ONCE: usize = 4;
/// How long the loop's end waits for the restarts it began, to end them itself: the program may be gone before their threads could.
const LAST_WAIT: Duration = Duration::from_secs(1);

/// t-13901: a look at the folder of an agent that is due to restart, on a thread of its own: a drive that does not answer keeps only that
/// thread, never the supervisor's lock.
pub(super) struct FolderLook {
    path: PathBuf,
    since: Instant,
    answer: mpsc::Receiver<(Result<agora_platform::HeldFolder, SupervisorError>, Place)>,
}

pub(super) enum Looked {
    /// It answered: what [`held_again`] says of a selected folder; nothing is held for any other.
    Answered(Result<Option<agora_platform::HeldFolder>, SupervisorError>),
    /// Not yet: the next tick asks again.
    NotYet,
    /// Not within [`LOOK_WAIT`]: this attempt failed. The look goes on, and the next attempt asks it, not the drive once more.
    Silent,
}

/// t-13901: the restarts the node's loop has begun, each on a thread of its own, so one that takes long (an adapter's handshake, a
/// folder that stops answering) holds up neither the others nor the loop. Dropped with the loop: what is begun is ended.
pub(crate) struct Restarts {
    done: Arc<RestartsDone>,
    begun: usize,
    waiting: VecDeque<RestartStep>,
}

type Begun = (RestartStep, Result<Spawned, SupervisorError>);

#[derive(Default)]
struct RestartsDone {
    /// `None` once the loop is over.
    list: Mutex<Option<Vec<Begun>>>,
    more: Condvar,
}

impl Restarts {
    pub(crate) fn new() -> Self {
        Self {
            done: Arc::new(RestartsDone {
                list: Mutex::new(Some(Vec::new())),
                more: Condvar::new(),
            }),
            begun: 0,
            waiting: VecDeque::new(),
        }
    }

    /// Begins `steps`, and those that waited for their turn, as far as [`STARTS_AT_ONCE`] lets them.
    pub(crate) fn begin(&mut self, steps: Vec<RestartStep>) {
        self.waiting.extend(steps);
        while self.begun < STARTS_AT_ONCE {
            let Some(step) = self.waiting.pop_front() else {
                return;
            };
            self.begun += 1;
            // Kept here too until its thread takes it: without a thread it is started here, as before.
            let step = Arc::new(Mutex::new(Some(step)));
            let (done, its) = (Arc::clone(&self.done), Arc::clone(&step));
            let start = move || {
                let step = its.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(step) = step {
                    done.start(step);
                }
            };
            if std::thread::Builder::new()
                .name("agent-restart".into())
                .spawn(start)
                .is_err()
            {
                let step = step.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(step) = step {
                    self.done.start(step);
                }
            }
        }
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.begun > 0 || !self.waiting.is_empty()
    }

    /// The restarts whose process started or failed to, to put back. Waits up to `wait` for all that are begun.
    pub(crate) fn take(&mut self, wait: Duration) -> Vec<Begun> {
        if self.begun == 0 {
            return Vec::new();
        }
        let begun = self.begun;
        let list = self.done.list.lock().unwrap_or_else(|e| e.into_inner());
        let (mut list, _) = self
            .done
            .more
            .wait_timeout_while(list, wait, |l| l.as_ref().is_some_and(|l| l.len() < begun))
            .unwrap_or_else(|e| e.into_inner());
        let ready = list.as_mut().map(std::mem::take).unwrap_or_default();
        drop(list);
        self.begun -= ready.len();
        self.begin(Vec::new());
        ready
    }
}

impl RestartsDone {
    /// Starts `step`'s process and hands it over. A panic in between is a failed start: its place and its agent are not held for good.
    fn start(&self, mut step: RestartStep) {
        let spawned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| step.spawn()))
            .unwrap_or_else(|_| Err(SupervisorError::Spawn("its start panicked".into())));
        self.put(step, spawned);
    }

    fn put(&self, step: RestartStep, spawned: Result<Spawned, SupervisorError>) {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(list) = list.as_mut() {
            list.push((step, spawned));
            self.more.notify_all();
            return;
        }
        drop(list);
        // The loop is over: nobody puts it back.
        if let Ok(process) = spawned {
            process.end();
        }
    }
}

impl Drop for Restarts {
    fn drop(&mut self) {
        self.waiting.clear();
        let begun = self.begun;
        let list = self.done.list.lock().unwrap_or_else(|e| e.into_inner());
        let (mut list, _) = self
            .done
            .more
            .wait_timeout_while(list, LAST_WAIT, |l| {
                l.as_ref().is_some_and(|l| l.len() < begun)
            })
            .unwrap_or_else(|e| e.into_inner());
        let left = list.take();
        drop(list);
        for (_, spawned) in left.into_iter().flatten() {
            if let Ok(process) = spawned {
                process.end();
            }
        }
    }
}

/// What a terminal agent's restart does once its process started ([`Supervisor::restarted_terminal`]).
pub(super) struct RestartedTerminal {
    pub(super) extras: Box<Extras>,
    pub(super) native: bool,
    pub(super) next: NextSession,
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
                .and_then(|p| p.start(&self._starting))
                .map(|l| Spawned(SpawnedWhat::Adapter(Box::new(l)))),
        };
        if let Some(hook) = &self.hook {
            hook();
        }
        spawned
    }
}

impl Supervisor {
    pub(crate) fn set_places(&mut self, places: Places) {
        self.places = places;
    }

    /// t-13863: asked outside the supervisor's lock ([`Places::look`] may wait for Git).
    pub(crate) fn places(&self) -> Places {
        self.places.clone()
    }

    /// t-6088 B3b (the node): the tick leaves the restarts it planned to the caller ([`Self::take_restarts`]), who starts them with the
    /// lock let go and puts them back ([`Self::put_back_restart`]). Off (the default, a `tick` of its own) they run in the tick.
    pub fn set_defer_restarts(&mut self, on: bool) {
        self.defer_restarts = on;
    }

    /// t-6088 B3b: the restarts the last tick planned, to start without the lock and put back.
    pub(crate) fn take_restarts(&mut self) -> Vec<RestartStep> {
        std::mem::take(&mut self.restarts_due)
    }

    /// t-13901: whether the folder of `id`, due to restart, answers: asked before the restart is planned, which reads it under the lock.
    /// `selected`: the folder a person selected (F1020), held as the look found it, so the start goes into exactly that one: a link
    /// swapped in for it is never followed ([`held_again`]), and one swapped in since is refused at the start.
    pub(super) fn look_at_folder(
        &mut self,
        id: &AgentId,
        path: &Path,
        selected: bool,
        project: &str,
    ) -> Looked {
        loop {
            let known = self.folder_looks.get(id).is_some_and(|l| l.path == path);
            if !known {
                let (say, answer) = mpsc::channel();
                let (at, look) = (path.to_path_buf(), self.folder_opener);
                let (places, project) = (self.places.clone(), project.to_string());
                let begun = std::thread::Builder::new()
                    .name("agent-folder".into())
                    .spawn(move || {
                        // Held first, so it is the held folder that is judged: one swapped in later is refused at the start.
                        let held = look(&at);
                        let _ = say.send((held, places.look(&at, &project)));
                    });
                if let Err(e) = begun {
                    return Looked::Answered(Err(SupervisorError::Spawn(e.to_string())));
                }
                self.folder_looks.insert(
                    id.clone(),
                    FolderLook {
                        path: path.to_path_buf(),
                        since: Instant::now(),
                        answer,
                    },
                );
            }
            let Some(look) = self.folder_looks.get(id) else {
                return Looked::NotYet;
            };
            let old = look.since.elapsed() >= LOOK_WAIT;
            // Waited for only when it has just begun: several that hang add nothing to the later ticks.
            let wait = if known { Duration::ZERO } else { LOOK_NOW };
            let answer = match look.answer.recv_timeout(wait) {
                Ok(a) => a,
                Err(mpsc::RecvTimeoutError::Timeout) if old => return Looked::Silent,
                Err(mpsc::RecvTimeoutError::Timeout) => return Looked::NotYet,
                Err(mpsc::RecvTimeoutError::Disconnected) => (
                    Err(SupervisorError::Spawn(
                        "the look at its folder ended".into(),
                    )),
                    Place::Its,
                ),
            };
            self.folder_looks.remove(id);
            // An answer that took long may be about another time: it is asked once more, now that it answers.
            if old {
                continue;
            }
            let (answer, place) = answer;
            if place == Place::NoAnswer {
                return Looked::Silent;
            }
            return Looked::Answered(if place == Place::Another {
                // t-13863: the agent is not started again in another project's folder, nor its launch's files written there.
                Err(SupervisorError::FolderMoved)
            } else if selected {
                answer.map(Some)
            } else {
                // Its own worktree: only that it answers counts here; the start says what is wrong with it.
                Ok(None)
            });
        }
    }

    /// A folder is held open only for an agent that waits to restart.
    pub(super) fn drop_old_looks(&mut self) {
        if self.folder_looks.is_empty() {
            return;
        }
        let (agents, adapters) = (&self.agents, &self.adapters);
        self.folder_looks.retain(|id, _| {
            agents.get(id).is_some_and(|e| e.restart_at.is_some())
                || adapters.get(id).is_some_and(|e| e.restart_at.is_some())
        });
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
