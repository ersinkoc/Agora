//! ADR-0210 sections 2 and 3: one pause of a machine's agents, from the telling up to the stop. Plain data with the time given from
//! outside: the node says at each look what it sees of the agents ([`Seen`]), and the answer says what is to be done ([`Next`]).
//! Nothing here tells, stops or refuses anything by itself, and nobody is stopped before everybody is ready or a person says so.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// How long an agent must have been done before it counts as ready: one that starts again within it was only between two steps.
pub const READY_HOLD: Duration = Duration::from_secs(10);
/// How long the question after the time's end waits for a person. Then the pause is off, so new work is not held for ever.
pub const ANSWER_WAIT: Duration = Duration::from_secs(60 * 60);

/// The longest a pause stays open, however often a person lets it wait longer: that is not signed, so without an end a hub could keep new
/// work off a machine for ever. Then the pause is off as if nobody had answered.
pub const OPEN_MAX: Duration = Duration::from_secs(12 * 60 * 60);

/// How long a finished pause says that an agent could not be stopped.
pub const SAY_NOT_STOPPED: Duration = Duration::from_secs(60 * 60);

/// What an agent's turn does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// None runs: idle, or done.
    Ended,
    Runs,
    /// It runs, and all it does is wait for mail (`inbox_wait`), as the node's own mesh server knows it.
    WaitsForMail,
}

/// One agent of the scope at a look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub turn: Turn,
    /// A question or an approval of it is open: only a person can go on with it.
    pub asks: bool,
    /// Prompts wait in its queue.
    pub queued: bool,
    /// It took the pause's message out of its inbox.
    pub told: bool,
    /// The agent that started it.
    pub parent: Option<String>,
}

impl Seen {
    /// Done for itself, its helpers aside.
    fn done(&self) -> bool {
        let turn = match self.turn {
            Turn::Ended => true,
            // It waits again after it read the message. Before that its wait is about to end.
            Turn::WaitsForMail => self.told,
            Turn::Runs => false,
        };
        turn && !self.asks && !self.queued
    }

    /// In the middle of something. An agent that only waits for mail is not.
    fn busy(&self) -> bool {
        self.turn == Turn::Runs || self.asks || self.queued
    }
}

/// What a person sees of one agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    WrappingUp,
    Ready,
    NeedsYou,
    /// Stopped by the pause; it can go on later.
    Paused,
    /// It runs on, so it was not stopped: who was paused could not be written down, or its keeper does not answer (ADR-0202).
    NotStopped,
    /// It was paused and runs again.
    Resumed,
}

/// Where the pause is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The agents wrap up, until this time.
    Waiting(Instant),
    /// The time is over and not all are ready: a person is asked, until this time.
    Asking(Instant),
    /// The stop has begun: nothing takes the pause back any more.
    Stopping,
    /// Everybody is stopped. The agents that wait to go on are those the session ledger keeps as paused.
    Paused,
    Off(Why),
}

impl Phase {
    /// Its name in the operational log.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Waiting(_) => "waiting",
            Self::Asking(_) => "asking",
            Self::Stopping => "stopping",
            Self::Paused => "paused",
            Self::Off(Why::Cancelled) => "cancelled",
            Self::Off(Why::Unanswered) => "unanswered",
        }
    }
}

/// Why a pause ended without a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Cancelled,
    /// Nobody answered for [`ANSWER_WAIT`].
    Unanswered,
}

/// What the node does after a look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Next {
    /// These joined the scope (they were starting already): they get the message too.
    pub tell: Vec<String>,
    /// The phase or a row is another than before: the windows are told.
    pub changed: bool,
    /// The stop begins now, with these agents, helpers before the ones that started them. Said once. `true`: it was in the middle of
    /// something when it was told or is now.
    pub stop: Option<Vec<(String, bool)>>,
}

/// A person's change was too late: the stop has begun, or the pause is off (`agent.pause_gone`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gone;

#[derive(Debug)]
struct Agent {
    row: Row,
    /// Since when it is done, its helpers with it.
    done_since: Option<Instant>,
    parent: Option<String>,
    /// [`Seen::busy`] at its first look.
    was_busy: bool,
    busy: bool,
    /// A question of it is open. The stop withdraws it, so "carry on" would answer nothing.
    asks: bool,
    /// The last look of the finished pause found it neither paused nor running.
    missed: bool,
}

impl Agent {
    /// "Carry on" is for it.
    fn in_the_middle(&self) -> bool {
        (self.was_busy || self.busy) && !self.asks
    }
}

/// One pause.
#[derive(Debug)]
pub struct Pause {
    phase: Phase,
    /// [`OPEN_MAX`] after its begin.
    last: Instant,
    agents: BTreeMap<String, Agent>,
    /// A person said "stop now": the next look begins the stop, unless "Wait longer" or Cancel comes first.
    stop_now: bool,
    /// Since when it is [`Phase::Paused`].
    finished: Option<Instant>,
    /// "Resume all" is under way.
    resumes: bool,
}

impl Pause {
    /// A pause that gives the agents `wait` from `now`. The first [`Pause::look`] names everyone to tell.
    pub fn new(wait: Duration, now: Instant) -> Self {
        Self {
            phase: Phase::Waiting(now + wait),
            last: now + OPEN_MAX,
            agents: BTreeMap::new(),
            stop_now: false,
            finished: None,
            resumes: false,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether new work is held off: until the pause is off or everybody is stopped. During the stop too, for those not stopped yet.
    pub fn holds(&self) -> bool {
        !matches!(self.phase, Phase::Off(_) | Phase::Paused)
    }

    /// Whether a person may still write to an agent of the scope: until the stop begins.
    pub fn takes_prompts(&self) -> bool {
        self.phase != Phase::Stopping
    }

    pub fn rows(&self) -> impl Iterator<Item = (&str, Row)> {
        self.agents.iter().map(|(id, a)| (id.as_str(), a.row))
    }

    /// One look: `seen` is every agent of the scope that runs or starts. One that is not in it any more has ended and is left out.
    pub fn look(&mut self, seen: &BTreeMap<String, Seen>, now: Instant) -> Next {
        let mut next = Next::default();
        if !self.open() {
            return next;
        }
        let before = self.agents.len();
        self.agents.retain(|id, _| seen.contains_key(id));
        next.changed = self.agents.len() != before;
        let held = held_by_helpers(seen);
        for (id, s) in seen {
            let a = self.agents.entry(id.clone()).or_insert_with(|| {
                next.tell.push(id.clone());
                next.changed = true;
                Agent {
                    row: Row::WrappingUp,
                    done_since: None,
                    parent: None,
                    was_busy: s.busy(),
                    busy: false,
                    asks: false,
                    missed: false,
                }
            });
            a.parent.clone_from(&s.parent);
            (a.busy, a.asks) = (s.busy(), s.asks);
            a.done_since =
                (s.done() && !held.contains(id.as_str())).then(|| a.done_since.unwrap_or(now));
            let row = if s.asks {
                Row::NeedsYou
            } else if a.done_since.is_some_and(|t| passed(t + READY_HOLD, now)) {
                Row::Ready
            } else {
                Row::WrappingUp
            };
            next.changed |= row != a.row;
            a.row = row;
        }
        let ready = self.agents.values().all(|a| a.row == Row::Ready);
        let phase = match self.phase {
            _ if ready || self.stop_now => {
                next.stop = Some(self.stop_order());
                Phase::Stopping
            }
            Phase::Waiting(until) if passed(until, now) => {
                Phase::Asking(self.last.min(now + ANSWER_WAIT))
            }
            Phase::Asking(until) if passed(until, now) => Phase::Off(Why::Unanswered),
            same => same,
        };
        next.changed |= phase != self.phase;
        self.phase = phase;
        next
    }

    /// "Wait longer": from now when the time is over, else on top of what is left, up to [`OPEN_MAX`] in all. Also takes back a
    /// "stop now" that no look has begun (as [`Self::cancel`] does).
    pub fn wait_longer(&mut self, more: Duration, now: Instant) -> Result<(), Gone> {
        let from = match self.phase {
            Phase::Waiting(until) => until.max(now),
            Phase::Asking(_) => now,
            Phase::Stopping | Phase::Paused | Phase::Off(_) => return Err(Gone),
        };
        self.stop_now = false;
        self.phase = Phase::Waiting(self.last.min(from + more));
        Ok(())
    }

    /// "Stop now", "Stop them anyway": the next look begins the stop, whoever still works.
    pub fn stop_now(&mut self) -> Result<(), Gone> {
        if !self.open() {
            return Err(Gone);
        }
        self.stop_now = true;
        Ok(())
    }

    /// "Cancel": the agents run on. Also after "stop now", as long as no look has begun the stop.
    pub fn cancel(&mut self) -> Result<(), Gone> {
        if !self.open() {
            return Err(Gone);
        }
        self.phase = Phase::Off(Why::Cancelled);
        Ok(())
    }

    /// The stop's outcome for one agent. `None`: it is not in the pause any more (it had ended, or a person stopped it).
    pub fn stopped(&mut self, agent: &str, row: Option<Row>) {
        match row {
            Some(row) => {
                if let Some(a) = self.agents.get_mut(agent) {
                    a.row = row;
                }
            }
            None => {
                self.agents.remove(agent);
            }
        }
    }

    /// The stop is over. An agent nothing was said of was not dealt with, and runs on.
    pub fn finish(&mut self, now: Instant) {
        if self.phase == Phase::Stopping {
            let rows = self.agents.values_mut();
            rows.filter(|a| a.row != Row::Paused)
                .for_each(|a| a.row = Row::NotStopped);
            self.phase = Phase::Paused;
            self.finished = Some(now);
        }
    }

    /// "Resume all" begins, once at a time. `Ok(false)`: it is under way.
    pub fn begin_resume(&mut self) -> Result<bool, Gone> {
        if self.phase != Phase::Paused {
            return Err(Gone);
        }
        Ok(!std::mem::replace(&mut self.resumes, true))
    }

    pub fn end_resume(&mut self) {
        self.resumes = false;
    }

    /// A finished pause's look: it keeps the agents that still wait (`paused`), the ones that went on (they run) and, for
    /// [`SAY_NOT_STOPPED`], the ones that were not stopped. `false` when nobody waits any more.
    fn still(
        &mut self,
        paused: impl Fn(&str) -> bool,
        runs: impl Fn(&str) -> bool,
        now: Instant,
    ) -> bool {
        let Some(since) = self.finished else {
            return true;
        };
        self.agents.retain(|id, a| {
            if a.row == Row::NotStopped {
                return !passed(since + SAY_NOT_STOPPED, now);
            }
            if paused(id) {
                (a.row, a.missed) = (Row::Paused, false);
            } else if a.row == Row::Paused {
                if runs(id) {
                    a.row = Row::Resumed;
                } else {
                    // Who runs was read a moment before who is paused: one that went on in between is seen at the next look.
                    return !std::mem::replace(&mut a.missed, true);
                }
            }
            true
        });
        self.agents.values().any(|a| a.row != Row::Resumed)
    }

    fn open(&self) -> bool {
        matches!(self.phase, Phase::Waiting(_) | Phase::Asking(_))
    }

    /// Helpers before the agents that started them: the ones with the most agents above them first, then by id.
    fn stop_order(&self) -> Vec<(String, bool)> {
        let above = |id: &str| parents(id, |p| self.agents.get(p)?.parent.as_deref()).count();
        let agents = self.agents.iter();
        let mut ids: Vec<(usize, &String, bool)> = agents
            .map(|(id, a)| (above(id), id, a.in_the_middle()))
            .collect();
        ids.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        ids.into_iter().map(|(_, id, b)| (id.clone(), b)).collect()
    }
}

/// The most pauses one machine knows of at a time, the finished ones whose agents still wait with them.
pub const MAX_PAUSES: usize = 8;

/// What a pause covers: one project's agents on this machine, or every agent of it (`None`).
pub type Scope = Option<String>;

/// Whether `scope` covers the agent `id`: by its project, or as a helper, or a helper's helper, of an agent of that project. `of` gives
/// an agent's project and the agent that started it.
pub fn covers<'a>(
    scope: &Scope,
    id: &'a str,
    of: impl Fn(&'a str) -> Option<(&'a str, Option<&'a str>)>,
) -> bool {
    let Some(project) = scope else {
        return true;
    };
    let its = |id: &'a str| of(id).is_some_and(|(p, _)| p == project);
    its(id) || parents(id, |id| of(id)?.1).any(its)
}

/// One agent of the machine that runs or starts, for [`Pauses::look`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub project: String,
    pub seen: Seen,
}

/// Why a pause was not opened. Nobody was told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// One that is open covers some of the same agents (`agent.pause_open`).
    Open,
    /// [`MAX_PAUSES`].
    TooMany,
}

#[derive(Debug)]
struct One {
    id: String,
    scope: Scope,
    pause: Pause,
}

/// The pauses of one machine: at most one open for the same agents.
#[derive(Debug, Default)]
pub struct Pauses(Vec<One>);

impl Pauses {
    /// Opens the pause `id`. `Ok(false)`: it is there already (asked again), and nothing changes.
    pub fn open(
        &mut self,
        id: &str,
        scope: Scope,
        wait: Duration,
        now: Instant,
    ) -> Result<bool, Refused> {
        if self.0.iter().any(|o| o.id == id) {
            return Ok(false);
        }
        let overlaps = |o: &One| o.scope.is_none() || scope.is_none() || o.scope == scope;
        if self.0.iter().any(|o| o.pause.holds() && overlaps(o)) {
            return Err(Refused::Open);
        }
        if self.0.len() >= MAX_PAUSES {
            return Err(Refused::TooMany);
        }
        self.0.push(One {
            id: id.to_string(),
            scope,
            pause: Pause::new(wait, now),
        });
        Ok(true)
    }

    /// `agent` waits in the finished pause `id`, which an earlier node made.
    pub fn restore(&mut self, id: &str, agent: &str, now: Instant) {
        if self.get(id).is_none() {
            let mut pause = Pause::new(Duration::ZERO, now);
            (pause.phase, pause.finished) = (Phase::Paused, Some(now));
            self.0.push(One {
                id: id.to_string(),
                scope: None,
                pause,
            });
        }
        let Some(pause) = self.get_mut(id) else {
            return;
        };
        let row = Agent {
            row: Row::Paused,
            done_since: None,
            parent: None,
            was_busy: false,
            busy: false,
            asks: false,
            missed: false,
        };
        pause.agents.insert(agent.to_string(), row);
    }

    pub fn get(&self, id: &str) -> Option<&Pause> {
        self.0.iter().find(|o| o.id == id).map(|o| &o.pause)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Pause> {
        self.0.iter_mut().find(|o| o.id == id).map(|o| &mut o.pause)
    }

    /// `id` is over and nothing waits for it any more: a pause that is off, or one whose agents all went on.
    pub fn forget(&mut self, id: &str) {
        self.0.retain(|o| o.id != id);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Their ids and what each covers, the oldest first.
    pub fn all(&self) -> impl Iterator<Item = (&str, Option<&str>, &Pause)> {
        self.0
            .iter()
            .map(|o| (o.id.as_str(), o.scope.as_deref(), &o.pause))
    }

    /// The finished pauses nobody waits in any more (`paused(pause, agent)`, `runs(agent)`), for [`Self::forget`].
    pub fn done(
        &mut self,
        paused: impl Fn(&str, &str) -> bool,
        runs: impl Fn(&str) -> bool,
        now: Instant,
    ) -> Vec<String> {
        let waits = |o: &mut One| o.pause.still(|agent| paused(&o.id, agent), &runs, now);
        self.0
            .iter_mut()
            .filter_map(|o| (!waits(o)).then(|| o.id.clone()))
            .collect()
    }

    /// Whether nothing new may start in `project`.
    pub fn holds_project(&self, project: &str) -> bool {
        self.held()
            .any(|o| o.scope.as_deref().is_none_or(|p| p == project))
    }

    /// Whether `agent` is in an open pause: it may start no helper, whatever project that would be in, and no mail wakes it.
    pub fn holds_agent(&self, agent: &str) -> bool {
        self.held().any(|o| o.pause.agents.contains_key(agent))
    }

    /// Whether a person's prompt for `agent` is refused, as its stop has begun.
    pub fn refuses_prompt(&self, agent: &str) -> bool {
        self.held()
            .any(|o| !o.pause.takes_prompts() && o.pause.agents.contains_key(agent))
    }

    fn held(&self) -> impl Iterator<Item = &One> {
        self.0.iter().filter(|o| o.pause.holds())
    }

    /// One look at every agent of the machine that runs or starts: each pause's answer, the open ones only. An agent belongs to one
    /// pause, the oldest that covers it: by its project, or as a helper of an agent of that pause.
    pub fn look(
        &mut self,
        agents: &BTreeMap<String, Running>,
        now: Instant,
    ) -> Vec<(String, Next)> {
        let mut taken = BTreeSet::new();
        let mut out = Vec::new();
        for o in self.0.iter_mut().filter(|o| o.pause.holds()) {
            let seen: BTreeMap<String, Seen> = agents
                .iter()
                .filter(|(id, _)| {
                    covers(&o.scope, id, |id| {
                        let a = agents.get(id)?;
                        Some((a.project.as_str(), a.seen.parent.as_deref()))
                    })
                })
                .filter(|(id, _)| !taken.contains(id.as_str()))
                .map(|(id, a)| (id.clone(), a.seen.clone()))
                .collect();
            taken.extend(seen.keys().cloned());
            let next = o.pause.look(&seen, now);
            if next != Next::default() {
                out.push((o.id.clone(), next));
            }
        }
        out
    }
}

fn passed(until: Instant, now: Instant) -> bool {
    now >= until
}

/// Every agent of the scope that a helper of it, or a helper's helper, holds: that one is not done.
fn held_by_helpers(seen: &BTreeMap<String, Seen>) -> BTreeSet<&str> {
    let mut held = BTreeSet::new();
    for (id, _) in seen.iter().filter(|(_, s)| !s.done()) {
        for p in parents(id, |p| seen.get(p)?.parent.as_deref()) {
            // Those above it are held already.
            if !held.insert(p) {
                break;
            }
        }
    }
    held
}

/// The agents above `id`, the nearest first, as far as `parent_of` knows them. Ends also when the parents would go round.
pub(crate) fn parents<'a>(
    id: &'a str,
    parent_of: impl Fn(&'a str) -> Option<&'a str>,
) -> impl Iterator<Item = &'a str> {
    let mut met = BTreeSet::from([id]);
    std::iter::successors(parent_of(id), move |p| parent_of(p)).take_while(move |p| met.insert(p))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);
    const SEC: Duration = Duration::from_secs(1);

    fn idle() -> Seen {
        Seen {
            turn: Turn::Ended,
            asks: false,
            queued: false,
            told: false,
            parent: None,
        }
    }

    fn works() -> Seen {
        Seen {
            turn: Turn::Runs,
            ..idle()
        }
    }

    fn helper(of: &str, s: Seen) -> Seen {
        Seen {
            parent: Some(of.into()),
            ..s
        }
    }

    fn all<const N: usize>(of: [(&str, Seen); N]) -> BTreeMap<String, Seen> {
        of.into_iter().map(|(id, s)| (id.to_string(), s)).collect()
    }

    fn row(p: &Pause, id: &str) -> Row {
        p.rows().find(|r| r.0 == id).unwrap().1
    }

    #[test]
    fn everybody_is_told_once_and_the_stop_waits_until_all_have_been_done_for_ten_seconds() {
        let t = Instant::now();
        let mut p = Pause::new(5 * MIN, t);
        let one = p.look(&all([("a", idle()), ("b", works())]), t);
        assert_eq!((one.tell, one.stop), (vec!["a".into(), "b".into()], None));
        // One that was starting already joins and is told too, alone.
        let both = all([("a", idle()), ("b", works()), ("c", idle())]);
        let two = p.look(&both, t + 9 * SEC);
        assert_eq!((two.tell, two.changed), (vec!["c".to_string()], true));
        let three = p.look(&both, t + 10 * SEC);
        assert_eq!((row(&p, "a"), row(&p, "b")), (Row::Ready, Row::WrappingUp));
        assert!(three.changed && three.stop.is_none());
        // Nothing new, nothing said.
        assert_eq!(p.look(&both, t + 11 * SEC), Next::default());
        // The ready one works again: not ready, and its ten seconds start anew.
        p.look(
            &all([("a", works()), ("b", idle()), ("c", idle())]),
            t + MIN,
        );
        assert_eq!(row(&p, "a"), Row::WrappingUp);
        let done = all([("a", idle()), ("b", idle()), ("c", idle())]);
        assert_eq!(p.look(&done, t + MIN + SEC).stop, None);
        assert_eq!(p.look(&done, t + MIN + 10 * SEC).stop, None);
        let last = p.look(&done, t + MIN + 11 * SEC);
        let order: Vec<_> = last.stop.unwrap().into_iter().map(|a| a.0).collect();
        assert_eq!(order, ["a", "b", "c"]);
        assert_eq!(p.phase(), Phase::Stopping);
        // Said once.
        assert_eq!(p.look(&done, t + 2 * MIN), Next::default());
    }

    #[test]
    fn a_wait_for_mail_is_ready_only_after_the_message_was_read() {
        let t = Instant::now();
        let mut p = Pause::new(5 * MIN, t);
        let waits = |told| Seen {
            turn: Turn::WaitsForMail,
            told,
            ..idle()
        };
        p.look(&all([("a", waits(false))]), t);
        assert_eq!(p.look(&all([("a", waits(false))]), t + MIN).stop, None);
        assert_eq!(row(&p, "a"), Row::WrappingUp);
        p.look(&all([("a", waits(true))]), t + MIN);
        assert!(p
            .look(&all([("a", waits(true))]), t + MIN + READY_HOLD)
            .stop
            .is_some());
    }

    #[test]
    fn a_question_a_waiting_prompt_and_a_helper_hold_an_agent() {
        let t = Instant::now();
        let mut p = Pause::new(5 * MIN, t);
        let asks = Seen {
            asks: true,
            ..idle()
        };
        let queued = Seen {
            queued: true,
            ..idle()
        };
        let seen = all([
            ("asks", asks),
            ("deep", helper("mid", works())),
            ("free", idle()),
            ("mid", helper("top", idle())),
            ("queued", queued),
            ("top", idle()),
        ]);
        p.look(&seen, t);
        p.look(&seen, t + MIN);
        let rows: Vec<_> = p.rows().collect();
        use Row::*;
        assert_eq!(
            rows,
            [
                ("asks", NeedsYou),
                ("deep", WrappingUp),
                ("free", Ready),
                ("mid", WrappingUp),
                ("queued", WrappingUp),
                ("top", WrappingUp)
            ]
        );
        // Its helper ended: what it held is free, and the agents above have their own ten seconds.
        let seen = all([("mid", helper("top", idle())), ("top", idle())]);
        assert_eq!(p.look(&seen, t + 2 * MIN).stop, None);
        let last = p.look(&seen, t + 2 * MIN + READY_HOLD);
        let order: Vec<_> = last.stop.unwrap().into_iter().map(|a| a.0).collect();
        assert_eq!(order, ["mid", "top"]);
    }

    #[test]
    fn a_person_is_asked_at_the_end_of_the_time_and_nobody_is_stopped_without_an_answer() {
        let t = Instant::now();
        let seen = all([("a", works()), ("b", idle())]);
        let mut p = Pause::new(5 * MIN, t);
        p.look(&seen, t);
        p.look(&seen, t + MIN);
        let over = p.look(&seen, t + 5 * MIN);
        assert_eq!(p.phase(), Phase::Asking(t + 65 * MIN));
        assert_eq!((over.changed, over.stop), (true, None));
        // "Wait 5 more minutes": from now, not from the end that has passed.
        p.wait_longer(5 * MIN, t + 20 * MIN).unwrap();
        assert_eq!(p.phase(), Phase::Waiting(t + 25 * MIN));
        p.wait_longer(5 * MIN, t + 21 * MIN).unwrap();
        assert_eq!(p.phase(), Phase::Waiting(t + 30 * MIN));
        p.look(&seen, t + 30 * MIN);
        assert_eq!(p.look(&seen, t + 89 * MIN), Next::default());
        let off = p.look(&seen, t + 90 * MIN);
        assert_eq!(
            (off.changed, off.stop, p.phase()),
            (true, None, Phase::Off(Why::Unanswered))
        );
        assert!(!p.holds());
        assert_eq!(p.stop_now(), Err(Gone));
    }

    #[test]
    fn a_person_stops_now_or_takes_it_back_until_the_stop_begins() {
        let t = Instant::now();
        let seen = all([("a", works()), ("h", helper("a", works()))]);
        let mut p = Pause::new(5 * MIN, t);
        p.look(&seen, t);
        p.stop_now().unwrap();
        assert!(p.takes_prompts());
        assert_eq!(
            p.look(&seen, t + SEC).stop,
            Some(vec![("h".into(), true), ("a".into(), true)])
        );
        assert!(p.holds() && !p.takes_prompts());
        assert_eq!(p.cancel(), Err(Gone));
        assert_eq!(p.wait_longer(MIN, t + SEC), Err(Gone));

        let mut p = Pause::new(5 * MIN, t);
        p.look(&seen, t);
        p.stop_now().unwrap();
        p.cancel().unwrap();
        assert_eq!(p.look(&seen, t + SEC), Next::default());
        assert_eq!(p.phase(), Phase::Off(Why::Cancelled));
    }

    #[test]
    fn wait_longer_before_stop_begins_clears_stop_now() {
        let t = Instant::now();
        let seen = all([("a", works())]);
        let mut p = Pause::new(5 * MIN, t);
        p.look(&seen, t);
        p.stop_now().unwrap();
        // Before the next look begins the stop, the person extends the pause.
        p.wait_longer(5 * MIN, t + SEC).unwrap();
        assert_eq!(p.phase(), Phase::Waiting(t + 10 * MIN));
        let next = p.look(&seen, t + 2 * SEC);
        assert_eq!(next.stop, None);
        assert_eq!(p.phase(), Phase::Waiting(t + 10 * MIN));
        // A new "stop now" after it still stops at the next look.
        p.stop_now().unwrap();
        assert!(p.look(&seen, t + 3 * SEC).stop.is_some());
        assert_eq!(p.phase(), Phase::Stopping);
    }

    /// Two entries that name each other as parent, which a damaged record could hold, hold each other and end nothing.
    #[test]
    fn parents_that_go_round_do_not_hang_a_look() {
        let t = Instant::now();
        let seen = all([("a", helper("b", works())), ("b", helper("a", idle()))]);
        let mut p = Pause::new(MIN, t);
        p.look(&seen, t);
        p.stop_now().unwrap();
        assert_eq!(p.look(&seen, t).stop.map(|s| s.len()), Some(2));
    }

    fn running(project: &str, seen: Seen) -> Running {
        Running {
            project: project.into(),
            seen,
        }
    }

    #[test]
    fn two_pauses_are_open_together_only_when_they_cover_different_agents() {
        let t = Instant::now();
        let mut all = Pauses::default();
        assert_eq!(all.open("p1", Some("x".into()), MIN, t), Ok(true));
        assert_eq!(all.open("p1", Some("x".into()), MIN, t), Ok(false));
        assert_eq!(all.open("p2", Some("x".into()), MIN, t), Err(Refused::Open));
        assert_eq!(all.open("p2", None, MIN, t), Err(Refused::Open));
        assert_eq!(all.open("p2", Some("y".into()), MIN, t), Ok(true));
        assert!(all.holds_project("x") && all.holds_project("y") && !all.holds_project("z"));
        // One that is off is in nobody's way.
        for p in ["p1", "p2"] {
            all.get_mut(p).unwrap().cancel().unwrap();
        }
        assert!(!all.holds_project("x"));
        assert_eq!(all.open("p3", None, MIN, t), Ok(true));
        assert!(all.holds_project("z"));
        assert_eq!(all.open("p4", Some("z".into()), MIN, t), Err(Refused::Open));
        all.get_mut("p3").unwrap().cancel().unwrap();
        for i in 3..MAX_PAUSES {
            assert_eq!(
                all.open(&format!("q{i}"), Some(i.to_string()), MIN, t),
                Ok(true)
            );
        }
        assert_eq!(
            all.open("last", Some("l".into()), MIN, t),
            Err(Refused::TooMany)
        );
        all.forget("p1");
        assert_eq!(all.open("last", Some("l".into()), MIN, t), Ok(true));
    }

    #[test]
    fn a_pause_takes_its_project_and_the_helpers_of_it_and_no_agent_twice() {
        let t = Instant::now();
        let agents: BTreeMap<String, Running> = [
            ("a", running("x", works())),
            ("a-help", running("y", helper("a", works()))),
            ("a-deep", running("z", helper("a-help", works()))),
            ("b", running("y", works())),
            ("c", running("z", works())),
        ]
        .into_iter()
        .map(|(id, a)| (id.to_string(), a))
        .collect();
        let mut all = Pauses::default();
        all.open("p1", Some("x".into()), MIN, t).unwrap();
        all.open("p2", Some("y".into()), MIN, t).unwrap();
        let told: Vec<_> = all
            .look(&agents, t)
            .into_iter()
            .map(|(id, n)| (id, n.tell))
            .collect();
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            told,
            [
                ("p1".to_string(), names(&["a", "a-deep", "a-help"])),
                ("p2".to_string(), names(&["b"]))
            ]
        );
        assert!(all.holds_agent("a-deep") && !all.holds_agent("c"));
        assert!(all.look(&agents, t + SEC).is_empty());
        all.get_mut("p1").unwrap().stop_now().unwrap();
        let next = all.look(&agents, t + SEC);
        let order: Vec<_> = next[0]
            .1
            .stop
            .iter()
            .flatten()
            .map(|a| a.0.clone())
            .collect();
        assert_eq!(order, names(&["a-deep", "a-help", "a"]));
        assert!(all.refuses_prompt("a") && !all.refuses_prompt("b"));
        // The agents of a pause that stops do not fall to another one.
        assert!(all.look(&agents, t + 2 * SEC).is_empty());
    }

    /// "Carry on" is for the agents that were in the middle of something: when they were told, or at the stop.
    #[test]
    fn the_stop_says_who_was_in_the_middle_of_something() {
        let t = Instant::now();
        let waits = Seen {
            turn: Turn::WaitsForMail,
            ..idle()
        };
        let mut p = Pause::new(MIN, t);
        p.look(
            &all([
                ("asks", works()),
                ("now", idle()),
                ("then", works()),
                ("waits", waits.clone()),
            ]),
            t,
        );
        p.stop_now().unwrap();
        let next = p.look(
            &all([
                (
                    "asks",
                    Seen {
                        asks: true,
                        ..works()
                    },
                ),
                ("now", works()),
                ("then", idle()),
                ("waits", waits),
            ]),
            t + SEC,
        );
        let said = |id: &str, busy| (id.to_string(), busy);
        assert_eq!(
            next.stop,
            Some(vec![
                // Its question goes with the stop: "carry on" would answer nothing.
                said("asks", false),
                said("now", true),
                said("then", true),
                said("waits", false)
            ])
        );
    }

    #[test]
    fn a_finished_pause_lasts_as_long_as_somebody_waits_in_it() {
        let t = Instant::now();
        let mut all_of = Pauses::default();
        all_of.open("p1", None, MIN, t).unwrap();
        let agents: BTreeMap<String, Running> = ["a", "failed", "gone"]
            .into_iter()
            .map(|id| (id.to_string(), running("x", idle())))
            .collect();
        all_of.look(&agents, t);
        all_of.get_mut("p1").unwrap().stop_now().unwrap();
        all_of.look(&agents, t);
        let nobody = |_: &str, _: &str| false;
        let none = |_: &str| false;
        assert!(all_of.done(nobody, none, t).is_empty(), "the stop runs");
        let p = all_of.get_mut("p1").unwrap();
        p.stopped("a", Some(Row::Paused));
        // Nothing is said of "failed": the stop did not get to it.
        p.stopped("gone", None);
        p.finish(t);
        assert_eq!(p.phase(), Phase::Paused);
        assert_eq!((p.cancel(), p.stop_now()), (Err(Gone), Err(Gone)));
        // New work starts again, and another pause may be opened.
        assert!(!all_of.holds_project("x") && !all_of.refuses_prompt("failed"));
        assert_eq!(all_of.open("p2", None, MIN, t), Ok(true));
        let a = |pause: &str, id: &str| pause == "p1" && id == "a";
        let later = t + SAY_NOT_STOPPED;
        assert!(all_of.done(a, none, later).is_empty());
        let rows: Vec<_> = all_of.get("p1").unwrap().rows().collect();
        assert_eq!(rows, [("a", Row::Paused)]);
        // Neither paused nor running: it may have gone on since who runs was read.
        assert!(all_of.done(nobody, none, later).is_empty());
        assert_eq!(all_of.done(nobody, none, later), ["p1"]);
    }

    #[test]
    fn an_agent_that_went_on_is_said_until_nobody_waits_any_more() {
        let t = Instant::now();
        let mut all_of = Pauses::default();
        for a in ["a", "b"] {
            all_of.restore("p1", a, t);
        }
        let b = |_: &str, id: &str| id == "b";
        assert!(all_of.done(b, |id| id == "a", t).is_empty());
        let rows = |p: &Pauses| -> Vec<_> { p.get("p1").unwrap().rows().map(|r| r.1).collect() };
        assert_eq!(rows(&all_of), [Row::Resumed, Row::Paused]);
        // It ended again since; the other one is brought back.
        let done = all_of.done(|_, _| false, |id| id == "b", t);
        assert_eq!(done, ["p1"]);
        assert_eq!(rows(&all_of), [Row::Resumed, Row::Resumed]);
    }

    /// Waiting longer is not signed: however often it is said, new work is not held off for ever.
    #[test]
    fn a_pause_that_is_made_to_wait_again_and_again_ends_after_twelve_hours() {
        let t = Instant::now();
        let seen = all([("a", works())]);
        let mut p = Pause::new(MIN, t);
        p.look(&seen, t);
        for _ in 0..7 {
            p.wait_longer(120 * MIN, t).unwrap();
        }
        assert_eq!(p.phase(), Phase::Waiting(t + OPEN_MAX));
        p.look(&seen, t + OPEN_MAX);
        p.wait_longer(120 * MIN, t + OPEN_MAX).unwrap();
        for _ in 0..2 {
            p.look(&seen, t + OPEN_MAX);
        }
        assert_eq!(p.phase(), Phase::Off(Why::Unanswered));
        // The question at the end gets only what is left.
        let mut p = Pause::new(MIN, t);
        p.wait_longer(OPEN_MAX - 2 * MIN, t).unwrap();
        p.look(&seen, t + OPEN_MAX - MIN);
        assert_eq!(p.phase(), Phase::Asking(t + OPEN_MAX));
    }

    #[test]
    fn a_finished_pause_is_resumed_once_at_a_time() {
        let t = Instant::now();
        let mut all_of = Pauses::default();
        for a in ["a", "b"] {
            all_of.restore("p1", a, t);
        }
        assert!(!all_of.holds_project("x"));
        let p = all_of.get_mut("p1").unwrap();
        assert_eq!((p.phase(), p.rows().count()), (Phase::Paused, 2));
        assert_eq!(p.begin_resume(), Ok(true));
        assert_eq!(p.begin_resume(), Ok(false));
        p.end_resume();
        assert_eq!((row(p, "a"), p.begin_resume()), (Row::Paused, Ok(true)));
        assert_eq!(Pause::new(MIN, t).begin_resume(), Err(Gone));
    }
}
