//! ADR-0210: what the node sees of its agents for the open pauses, and the way their message goes.

use super::*;
use crate::pause::{Next, Phase, Running, Seen, Turn};
use crate::pause_run::{Mail, PauseRun, Person};
use crate::supervisor::AgentView;

impl Mail for crate::mesh_server::MeshServer {
    fn tell(&self, by: &Person, to: &AgentId, text: &str) -> Option<String> {
        self.pause_tell(&by.id, &by.name, to, text)
    }

    fn unread(&self, to: &AgentId, item: &str) -> bool {
        self.pause_unread(to, item)
    }

    fn take_back(&self, to: &AgentId, item: &str) -> bool {
        self.pause_take_back(to, item)
    }
}

/// What the pause needs of one agent, beside its view.
struct Facts {
    /// Of a structured agent: a turn runs, prompts wait ([`Supervisor::adapter_turn`]).
    turn: Option<(bool, bool)>,
    /// It is being started, or waits for a restart.
    starts: bool,
    in_wait: bool,
    /// A decision of a person is asked for it.
    asked: bool,
}

/// One agent as the pause sees it. An agent whose state is not known counts as working: the person is asked in the end.
fn seen(v: &AgentView, f: &Facts) -> Seen {
    let (in_turn, queued) = f.turn.unwrap_or((false, false));
    let rests = matches!(v.state, AgentState::Idle | AgentState::Done);
    let turn = if f.starts {
        Turn::Runs
    } else if v.kind == crate::manifests::SHELL_KIND && v.runs_inside.is_none() {
        // A plain terminal has no turn. The preview says that it closes.
        Turn::Ended
    } else if rests && !in_turn {
        Turn::Ended
    } else if f.in_wait {
        Turn::WaitsForMail
    } else {
        Turn::Runs
    };
    Seen {
        turn,
        asks: f.asked || v.state == AgentState::Blocked,
        queued,
        told: false,
        parent: v.parent.as_ref().map(|p| p.as_str().to_string()),
    }
}

/// One look for the open pauses, nothing at all without one. Takes the supervisor's lock, then the mesh's, each alone.
pub(super) fn look_for_pauses(
    pauses: &PauseRun,
    sup: &Mutex<Supervisor>,
    mesh: &crate::mesh_server::MeshServer,
    approvals: &crate::approvals::NodeApprovals,
    ledger: &crate::ledger::Ledger,
    now: Instant,
) -> Vec<(String, Phase, Next)> {
    if !pauses.any() {
        return Vec::new();
    }
    let asked: std::collections::BTreeSet<String> = approvals
        .waiting()
        .into_iter()
        .map(|p| p.agent_id)
        .collect();
    // Read here and not taken from the loop: a prompt sent since then must count.
    let alive: Vec<_> = {
        let s = sup.lock().unwrap_or_else(|e| e.into_inner());
        s.list()
            .into_iter()
            .filter_map(|v| {
                let starts = s.still_starting(&v.id) || (!v.running && s.live(&v.id));
                (v.running || starts).then(|| {
                    let turn = s.adapter_turn(&v.id);
                    (v, turn, starts)
                })
            })
            .collect()
    };
    let ids: Vec<AgentId> = alive.iter().map(|(v, ..)| v.id.clone()).collect();
    let agents = alive
        .into_iter()
        .zip(mesh.unread_of(&ids))
        .map(|((v, turn, starts), (in_wait, _))| {
            let facts = Facts {
                turn,
                starts,
                in_wait,
                asked: asked.contains(v.id.as_str()),
            };
            let seen = seen(&v, &facts);
            let project = v.project;
            (v.id.as_str().to_string(), Running { project, seen })
        })
        .collect();
    let paused = |pause: &str, agent: &str| {
        let entry = ledger.get(agent);
        entry.is_some_and(|e| e.paused().is_some_and(|p| p.id == pause))
    };
    pauses.look(agents, mesh, paused, now)
}

/// Tells the hub what became another of the pauses. Not once the node itself stops: a stop that it breaks off counts as over
/// ([`crate::control::pausing::stop_all`]), and the agents it did not get to would be shown as a failure.
pub(super) fn say_changes(
    pauses: &PauseRun,
    ledger: &crate::ledger::Ledger,
    events: &EventSink,
    stop: &AtomicBool,
    now: Instant,
) {
    if !pauses.any() {
        return;
    }
    let changes = pauses.changes(|_, agent| ledger.pause_code(agent), now, now_ms());
    if stop.load(Ordering::Acquire) {
        return;
    }
    for p in changes {
        events.agents_pause_changed(p);
    }
}

/// Begins what the pauses ask for, each on a thread of its own: the stop of one that is ready (an agent's end takes up to 6 s) and a
/// "Resume all". Mail for agents outside the pause goes on meanwhile. One that cannot be started is tried again at the next look.
pub(super) fn begin_work(ctx: &Arc<ControlContext>, pauses: &Arc<PauseRun>, policy: &Path) {
    let begin = |id: &str, work: Box<dyn FnOnce() + Send>| {
        let named = std::thread::Builder::new().name("agora-pause".into());
        let begun = named.spawn(work);
        if let Err(e) = &begun {
            // Operational log, not UI text.
            crate::log_line!("pause {id}: its work did not start: {e}");
        }
        begun.is_ok()
    };
    for stop in pauses.take_stops() {
        let (ctx, run, again) = (Arc::clone(ctx), Arc::clone(pauses), stop.clone());
        let work = move || crate::control::pausing::stop_all(&ctx, &run, &stop);
        if !begin(&again.id, Box::new(work)) {
            pauses.put_back(again);
        }
    }
    for resume in pauses.take_resumes() {
        let (ctx, run, this) = (Arc::clone(ctx), Arc::clone(pauses), resume.clone());
        let carry_on = !read_policy(policy).resume.no_carry_on;
        let groups = (AUTO_RESUME_MAX, AUTO_RESUME_GAP);
        let work = move || crate::control::pausing::resume_all(&ctx, &run, &this, carry_on, groups);
        if !begin(&resume.pause, Box::new(work)) {
            pauses.resumed(&resume.pause);
            let _ = pauses.ask(resume);
        }
    }
}
