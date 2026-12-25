//! ADR-0210 section 3: the machine's open pauses ([`Pauses`]) with what each says to its agents. The message goes the way a person's
//! message goes and no other: one inbox item per agent, provenance the person's. The words are the person's too; nothing here adds any.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_protocol::v1::{
    AgentsPauseAfterRestart as After, AgentsPauseChanged, AgentsPausePhase as PhaseSaid,
    AgentsPauseRow, AgentsPauseRowState as RowState,
};

use crate::pause::{Gone, Next, Pause, Pauses, Phase, Refused, Row, Running, Scope, Why};

/// What a pause needs of the mesh.
pub trait Mail {
    /// Files `text` for `to` as the person's message and gives the item's id; `None` when it cannot be filed now (an agent that has
    /// not joined yet, say). It is tried again at the next look.
    fn tell(&self, by: &Person, to: &AgentId, text: &str) -> Option<String>;
    /// Whether the item still waits for the agent.
    fn unread(&self, to: &AgentId, item: &str) -> bool;
    /// Takes the item back, unless the agent has read it.
    fn take_back(&self, to: &AgentId, item: &str) -> bool;
}

/// Who asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// `person:<id>`.
    pub id: String,
    pub name: String,
}

/// A person's request, checked by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub id: String,
    pub scope: Scope,
    pub by: Person,
    /// What the agents are told now.
    pub text: String,
    /// What the ones that read it are told when the pause ends without a stop.
    pub off_text: String,
    pub wait: Duration,
    /// They go on by themselves once the machine was restarted.
    pub go_on: bool,
}

/// The agents one pause stops now, in this order ([`Next::stop`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub id: String,
    pub go_on: bool,
    pub agents: Vec<(String, bool)>,
}

#[derive(Debug)]
struct Said {
    by: Person,
    text: String,
    off_text: String,
    go_on: bool,
    /// The item each agent got; `None`: not filed yet.
    items: BTreeMap<String, Option<String>>,
}

#[derive(Debug, Default)]
struct State {
    pauses: Pauses,
    said: BTreeMap<String, Said>,
    /// Begun and not taken by the thread that stops them yet.
    stops: Vec<Stop>,
    /// The "Resume all" asked for and not begun yet.
    resumes: Vec<Resume>,
    /// Those under way, at most one of a pause.
    resuming: Vec<Resume>,
    over: Vec<Over>,
    shown: BTreeMap<String, Shown>,
    /// How the pauses ended that are forgotten since the last [`PauseRun::changes`].
    ended: Vec<AgentsPauseChanged>,
    /// How the last [`KEPT`] forgotten pauses ended: the same request again is told that and opens no second pause.
    kept: VecDeque<AgentsPauseChanged>,
}

const KEPT: usize = 16;

/// What a person sees of a pause beside its rows.
#[derive(Debug, Default)]
struct Shown {
    /// Empty: not known.
    person: String,
    go_on: bool,
    /// What the windows were told last.
    last: Option<AgentsPauseChanged>,
}

/// "Resume all" of one pause: of its agents in `project` only, when that is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    pub pause: String,
    pub project: Option<String>,
    /// Nobody asks now: the machine was restarted, and the person said in advance that these agents go on then.
    pub by_itself: bool,
}

/// The end of a wait moves by this much without being said again: it is worked out from two clocks at each look.
const END_MOVES_MS: u64 = 2_000;

/// The pause `id` as the windows see it; `code(pause, agent)` is why a paused agent did not come back when that was tried.
fn view(
    pauses: &Pauses,
    shown: &BTreeMap<String, Shown>,
    id: &str,
    code: &impl Fn(&str, &str) -> String,
    now: Instant,
    now_ms: u64,
) -> Option<AgentsPauseChanged> {
    let (_, scope, pause) = pauses.all().find(|(other, ..)| *other == id)?;
    let at = |until: Instant| {
        let left = until.saturating_duration_since(now).as_millis();
        now_ms.saturating_add(u64::try_from(left).unwrap_or(u64::MAX))
    };
    let (phase, ends_at_ms) = match pause.phase() {
        Phase::Waiting(until) => (PhaseSaid::Waiting, at(until)),
        Phase::Asking(until) => (PhaseSaid::Asking, at(until)),
        Phase::Stopping => (PhaseSaid::Stopping, 0),
        Phase::Paused => (PhaseSaid::Paused, 0),
        Phase::Off(Why::Cancelled) => (PhaseSaid::Cancelled, 0),
        Phase::Off(Why::Unanswered) => (PhaseSaid::Unanswered, 0),
    };
    let rows = pause.rows().take(ROWS_MAX).map(|(agent, row)| {
        let state = match row {
            Row::WrappingUp => RowState::WrappingUp,
            Row::Ready => RowState::Ready,
            Row::NeedsYou => RowState::NeedsYou,
            Row::Paused => RowState::Paused,
            Row::NotStopped => RowState::NotStopped,
            Row::Resumed => RowState::Resumed,
        };
        AgentsPauseRow {
            agent_id: agent.to_string(),
            state: state as i32,
            code: if row == Row::Paused {
                code(id, agent)
            } else {
                String::new()
            },
        }
    });
    let of = shown.get(id);
    let go_on = of.is_some_and(|s| s.go_on);
    Some(AgentsPauseChanged {
        pause_id: id.to_string(),
        project_id: scope.unwrap_or_default().to_string(),
        phase: phase as i32,
        ends_at_ms,
        after_restart: if go_on { After::GoOn } else { After::Wait } as i32,
        person_id: of.map(|s| s.person.clone()).unwrap_or_default(),
        // The hub names people, a machine never does.
        person_name: String::new(),
        rows: rows.collect(),
    })
}

/// The most rows one pause says (`AgentsPauseChanged.rows`).
const ROWS_MAX: usize = 512;

/// How long the word that a pause is over is tried for an agent it could not be filed for (the person's rate is used up, say).
const OFF_TRIES: Duration = Duration::from_secs(10 * 60);

/// Agents that read of a pause and do not know yet that it is off. It holds nothing any more.
#[derive(Debug)]
struct Over {
    id: String,
    by: Person,
    text: String,
    agents: Vec<String>,
    until: Instant,
}

impl Over {
    /// `false`: nobody is left to be told.
    fn tell(&mut self, runs: impl Fn(&str) -> bool, mail: &impl Mail, now: Instant) -> bool {
        self.agents
            .retain(|a| runs(a) && mail.tell(&self.by, &AgentId::new(a), &self.text).is_none());
        if now >= self.until {
            for agent in &self.agents {
                // Operational log, not UI text.
                crate::log_line!("pause {}: {agent} was not told that it is off", self.id);
            }
            return false;
        }
        !self.agents.is_empty()
    }
}

/// The machine's pauses. Its lock is a leaf: held for one look, the mesh's own taken under it, never the supervisor's.
#[derive(Debug, Default)]
pub struct PauseRun(Mutex<State>);

impl PauseRun {
    fn st(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens the pause: from now on nothing new starts in its scope, and the next look tells its agents. `Ok(false)`: asked again.
    pub fn open(&self, ask: Ask, now: Instant) -> Result<bool, Refused> {
        let mut st = self.st();
        let new = st.pauses.open(&ask.id, ask.scope, ask.wait, now)?;
        if new {
            let person = ask.by.id.strip_prefix("person:").unwrap_or(&ask.by.id);
            let shown = Shown {
                person: person.to_string(),
                go_on: ask.go_on,
                last: None,
            };
            st.shown.insert(ask.id.clone(), shown);
            let said = Said {
                by: ask.by,
                text: ask.text,
                off_text: ask.off_text,
                go_on: ask.go_on,
                items: BTreeMap::new(),
            };
            st.said.insert(ask.id, said);
        }
        Ok(new)
    }

    /// A person's change to the pause `id`: wait longer, stop now or cancel ([`Pause`]). [`Gone`] when there is none any more.
    pub fn change(
        &self,
        id: &str,
        change: impl FnOnce(&mut Pause) -> Result<(), Gone>,
    ) -> Result<(), Gone> {
        change(self.st().pauses.get_mut(id).ok_or(Gone)?)
    }

    /// How the pause `id` ended, when it is one of the last that did.
    pub fn end(&self, id: &str) -> Option<AgentsPauseChanged> {
        let st = self.st();
        st.kept.iter().find(|p| p.pause_id == id).cloned()
    }

    pub fn phase(&self, id: &str) -> Option<Phase> {
        self.st().pauses.get(id).map(Pause::phase)
    }

    /// Its agents as a person sees them, by id.
    pub fn rows(&self, id: &str) -> Vec<(String, Row)> {
        let st = self.st();
        let rows = st.pauses.get(id).into_iter().flat_map(Pause::rows);
        rows.map(|(agent, row)| (agent.to_string(), row)).collect()
    }

    /// See [`Pauses::holds_project`].
    pub fn holds_project(&self, project: &str) -> bool {
        self.st().pauses.holds_project(project)
    }

    /// See [`Pauses::holds_agent`].
    pub fn holds_agent(&self, agent: &str) -> bool {
        self.st().pauses.holds_agent(agent)
    }

    /// See [`Pauses::refuses_prompt`].
    pub fn refuses_prompt(&self, agent: &str) -> bool {
        self.st().pauses.refuses_prompt(agent)
    }

    /// Whether there is any pause: without one a look has nothing to do, and nobody needs to gather what it sees.
    pub fn any(&self) -> bool {
        let st = self.st();
        !st.pauses.is_empty() || !st.over.is_empty() || !st.ended.is_empty()
    }

    /// The pause `id` as it is now, for the answer to a person's command. See [`view`].
    pub fn view(
        &self,
        id: &str,
        code: impl Fn(&str, &str) -> String,
        now: Instant,
        now_ms: u64,
    ) -> Option<AgentsPauseChanged> {
        let st = self.st();
        view(&st.pauses, &st.shown, id, &code, now, now_ms)
    }

    /// Every pause as it is now, for a window's hub that lost what it was told.
    pub fn views(
        &self,
        code: impl Fn(&str, &str) -> String,
        now: Instant,
        now_ms: u64,
    ) -> Vec<AgentsPauseChanged> {
        let st = self.st();
        st.pauses
            .all()
            .filter_map(|(id, ..)| view(&st.pauses, &st.shown, id, &code, now, now_ms))
            .collect()
    }

    /// The pauses that are another than the windows were told last, and those that ended since: each is to be said once.
    pub fn changes(
        &self,
        code: impl Fn(&str, &str) -> String,
        now: Instant,
        now_ms: u64,
    ) -> Vec<AgentsPauseChanged> {
        let mut st = self.st();
        let mut out = std::mem::take(&mut st.ended);
        let ids: Vec<String> = st.pauses.all().map(|(id, ..)| id.to_string()).collect();
        for id in ids {
            let Some(mut is) = view(&st.pauses, &st.shown, &id, &code, now, now_ms) else {
                continue;
            };
            let last = &mut st.shown.entry(id).or_default().last;
            if let Some(was) = last {
                if was.ends_at_ms.abs_diff(is.ends_at_ms) < END_MOVES_MS {
                    is.ends_at_ms = was.ends_at_ms;
                }
                if *was == is {
                    continue;
                }
            }
            *last = Some(is.clone());
            out.push(is);
        }
        out
    }

    /// The stops that began since the last call. Who takes one stops its agents, says each outcome ([`Self::stopped`]) and then
    /// [`Self::finish`].
    pub fn take_stops(&self) -> Vec<Stop> {
        std::mem::take(&mut self.st().stops)
    }

    /// `stop` could not be started: [`Self::take_stops`] gives it again.
    pub fn put_back(&self, stop: Stop) {
        self.st().stops.push(stop);
    }

    /// At the node's start: the agents that wait in a pause, as the session ledger kept them (the pause, the agent, whether it goes on by
    /// itself). Each pause is a finished one again; what it covered and who asked is not kept.
    pub fn restore<'a>(
        &self,
        paused: impl IntoIterator<Item = (&'a str, &'a str, bool)>,
        now: Instant,
    ) {
        let mut st = self.st();
        for (id, agent, go_on) in paused {
            st.pauses.restore(id, agent, now);
            st.shown.entry(id.to_string()).or_default().go_on = go_on;
        }
    }

    /// "Resume all" of the finished pause `id`, or of its agents in `project`. `Ok(false)`: it was asked for already and is not over.
    pub fn ask_resume(&self, id: &str, project: Option<&str>) -> Result<bool, Gone> {
        self.ask(Resume {
            pause: id.to_string(),
            project: project.map(str::to_string),
            by_itself: false,
        })
    }

    /// See [`Self::ask_resume`].
    pub fn ask(&self, ask: Resume) -> Result<bool, Gone> {
        let mut st = self.st();
        if st.pauses.get(&ask.pause).ok_or(Gone)?.phase() != Phase::Paused {
            return Err(Gone);
        }
        let new = !st.resumes.contains(&ask) && !st.resuming.contains(&ask);
        if new {
            st.resumes.push(ask);
        }
        Ok(new)
    }

    /// What to resume now, one at a time of each pause: the others wait for it. Who takes one says [`Self::resumed`] at its end.
    pub fn take_resumes(&self) -> Vec<Resume> {
        let mut st = self.st();
        let st = &mut *st;
        let mut now: Vec<Resume> = Vec::new();
        st.resumes.retain(|r| {
            let begins = st.pauses.get_mut(&r.pause).map(Pause::begin_resume);
            if begins == Some(Ok(true)) {
                now.push(r.clone());
            }
            begins == Some(Ok(false))
        });
        st.resuming.extend(now.iter().cloned());
        now
    }

    /// See [`Pause::end_resume`].
    pub fn resumed(&self, id: &str) {
        let mut st = self.st();
        st.resuming.retain(|r| r.pause != id);
        if let Some(p) = st.pauses.get_mut(id) {
            p.end_resume();
        }
    }

    /// See [`Pause::stopped`].
    pub fn stopped(&self, id: &str, agent: &str, row: Option<Row>) {
        if let Some(p) = self.st().pauses.get_mut(id) {
            p.stopped(agent, row);
        }
    }

    /// See [`Pause::finish`].
    pub fn finish(&self, id: &str, now: Instant) {
        if let Some(p) = self.st().pauses.get_mut(id) {
            p.finish(now);
        }
    }

    /// One look at every agent of the machine that runs or starts. Fills in [`crate::pause::Seen::told`] itself, files and takes back
    /// what is to be said, and gives the changed pauses; a stop that begins waits in [`Self::take_stops`]. A pause that is off is
    /// forgotten, and a finished one once none of its agents waits to go on: `paused(pause, agent)`.
    pub fn look(
        &self,
        mut agents: BTreeMap<String, Running>,
        mail: &impl Mail,
        paused: impl Fn(&str, &str) -> bool,
        now: Instant,
    ) -> Vec<(String, Phase, Next)> {
        let mut st = self.st();
        let State {
            pauses,
            said,
            stops,
            over,
            shown,
            ended,
            kept,
            ..
        } = &mut *st;
        over.retain_mut(|o| o.tell(|a| agents.contains_key(a), mail, now));
        // Nobody waits in it any more, or it is off: said once more, then forgotten.
        let mut end = |pauses: &mut Pauses, id: &str, done: bool| {
            if let Some(mut last) = view(pauses, shown, id, &|_, _| String::new(), now, 0) {
                if done {
                    last.phase = PhaseSaid::Done as i32;
                }
                kept.truncate(KEPT - 1);
                kept.push_front(last.clone());
                ended.push(last);
            }
            pauses.forget(id);
            shown.remove(id);
        };
        for id in pauses.done(paused, |a| agents.contains_key(a), now) {
            end(pauses, &id, true);
            said.remove(&id);
        }
        for s in said.values() {
            for (agent, item) in &s.items {
                if let (Some(a), Some(item)) = (agents.get_mut(agent), item) {
                    a.seen.told = !mail.unread(&AgentId::new(agent), item);
                }
            }
        }
        let mut out = Vec::new();
        let mut looked = pauses.look(&agents, now);
        for (id, s) in said.iter_mut() {
            let next = looked
                .iter()
                .position(|(p, _)| p == id)
                .map(|at| looked.swap_remove(at).1)
                .unwrap_or_default();
            let Some(phase) = pauses.get(id).map(Pause::phase) else {
                continue;
            };
            s.items.retain(|agent, _| agents.contains_key(agent));
            for agent in &next.tell {
                s.items.insert(agent.clone(), None);
            }
            match phase {
                Phase::Waiting(_) | Phase::Asking(_) => s.tell(mail),
                Phase::Stopping | Phase::Paused => drop(s.take_back(mail)),
                Phase::Off(_) => {
                    let mut o = Over {
                        id: id.clone(),
                        by: s.by.clone(),
                        text: s.off_text.clone(),
                        agents: s.take_back(mail),
                        until: now + OFF_TRIES,
                    };
                    if o.tell(|_| true, mail, now) {
                        over.push(o);
                    }
                }
            }
            if let Some(agents) = &next.stop {
                stops.push(Stop {
                    id: id.clone(),
                    go_on: s.go_on,
                    agents: agents.clone(),
                });
            }
            if next != Next::default() || matches!(phase, Phase::Off(_)) {
                out.push((id.clone(), phase, next));
            }
        }
        for (id, phase, _) in &out {
            if matches!(phase, Phase::Off(_)) {
                end(pauses, id, false);
                said.remove(id);
            }
        }
        out
    }
}

impl Said {
    fn tell(&mut self, mail: &impl Mail) {
        for (agent, item) in self.items.iter_mut().filter(|(_, item)| item.is_none()) {
            *item = mail.tell(&self.by, &AgentId::new(agent), &self.text);
        }
    }

    /// Nobody reads "save your work" after the stop or the end of the pause. Gives the agents that did read it.
    fn take_back(&mut self, mail: &impl Mail) -> Vec<String> {
        std::mem::take(&mut self.items)
            .into_iter()
            .filter(|(agent, item)| {
                item.as_ref()
                    .is_some_and(|item| !mail.take_back(&AgentId::new(agent), item))
            })
            .map(|(agent, _)| agent)
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::pause::{Seen, Turn, Why, READY_HOLD};
    use std::cell::{Cell, RefCell};

    /// Its id, its text and whether it was read.
    type Item = (String, String, bool);

    /// Each agent's items: `(id, text, read)`. An agent that is not in it has not joined the mesh.
    #[derive(Default)]
    struct Post {
        inboxes: RefCell<BTreeMap<String, Vec<Item>>>,
        /// It takes nothing more.
        full: Cell<bool>,
    }

    impl Post {
        fn with(agents: &[&str]) -> Self {
            let inboxes = agents.iter().map(|a| (a.to_string(), vec![])).collect();
            Self {
                inboxes: RefCell::new(inboxes),
                full: Cell::new(false),
            }
        }

        fn read(&self, agent: &str) {
            for item in self.inboxes.borrow_mut().get_mut(agent).unwrap() {
                item.2 = true;
            }
        }

        fn texts(&self, agent: &str) -> Vec<String> {
            self.inboxes.borrow()[agent]
                .iter()
                .map(|i| i.1.clone())
                .collect()
        }
    }

    impl Mail for Post {
        fn tell(&self, by: &Person, to: &AgentId, text: &str) -> Option<String> {
            assert_eq!(by.id, "person:p");
            if self.full.get() {
                return None;
            }
            let mut all = self.inboxes.borrow_mut();
            let inbox = all.get_mut(to.as_str())?;
            let id = format!("m-{}", inbox.len());
            inbox.push((id.clone(), text.into(), false));
            Some(id)
        }

        fn unread(&self, to: &AgentId, item: &str) -> bool {
            self.inboxes.borrow()[to.as_str()]
                .iter()
                .any(|i| i.0 == item && !i.2)
        }

        fn take_back(&self, to: &AgentId, item: &str) -> bool {
            let unread = self.unread(to, item);
            if unread {
                let mut all = self.inboxes.borrow_mut();
                all.get_mut(to.as_str()).unwrap().retain(|i| i.0 != item);
            }
            unread
        }
    }

    fn ask(id: &str) -> Ask {
        Ask {
            id: id.into(),
            scope: None,
            by: Person {
                id: "person:p".into(),
                name: "P".into(),
            },
            text: "save".into(),
            off_text: "go on".into(),
            wait: Duration::from_secs(300),
            go_on: true,
        }
    }

    /// None of them is paused.
    fn nobody(_: &str, _: &str) -> bool {
        false
    }

    fn agents(of: &[(&str, Turn)]) -> BTreeMap<String, Running> {
        of.iter()
            .map(|(id, turn)| {
                let seen = Seen {
                    turn: *turn,
                    asks: false,
                    queued: false,
                    told: false,
                    parent: None,
                };
                let project = "x".to_string();
                (id.to_string(), Running { project, seen })
            })
            .collect()
    }

    #[test]
    fn each_agent_gets_the_message_once_also_one_that_joins_the_mesh_later() {
        let (t, run) = (Instant::now(), PauseRun::default());
        let post = Post::with(&["a"]);
        assert_eq!(run.open(ask("p1"), t), Ok(true));
        assert_eq!(run.open(ask("p1"), t), Ok(false));
        assert_eq!(run.open(ask("p2"), t), Err(Refused::Open));
        let two = agents(&[("a", Turn::Runs), ("late", Turn::Runs)]);
        run.look(two.clone(), &post, nobody, t);
        post.inboxes.borrow_mut().insert("late".into(), vec![]);
        for _ in 0..3 {
            run.look(two.clone(), &post, nobody, t);
        }
        assert_eq!(
            (post.texts("a"), post.texts("late")),
            (vec!["save".into()], vec!["save".into()])
        );
    }

    #[test]
    fn a_wait_for_mail_counts_once_the_message_was_read_and_what_is_unread_at_the_stop_is_taken_back(
    ) {
        let (t, run) = (Instant::now(), PauseRun::default());
        let post = Post::with(&["idle", "waits"]);
        run.open(ask("p1"), t).unwrap();
        let two = agents(&[("idle", Turn::Ended), ("waits", Turn::WaitsForMail)]);
        run.look(two.clone(), &post, nobody, t);
        assert!(run.look(two.clone(), &post, nobody, t + READY_HOLD)[0]
            .2
            .stop
            .is_none());
        post.read("waits");
        run.look(two.clone(), &post, nobody, t + READY_HOLD);
        let out = run.look(two, &post, nobody, t + 2 * READY_HOLD);
        assert_eq!(out[0].1, Phase::Stopping);
        let agents = vec![("idle".to_string(), false), ("waits".to_string(), false)];
        let (id, go_on) = ("p1".to_string(), true);
        assert_eq!(run.take_stops(), [Stop { id, go_on, agents }]);
        assert!(run.take_stops().is_empty(), "taken once");
        let agents = vec![("idle".to_string(), false)];
        let back = Stop {
            id: "p1".into(),
            go_on,
            agents,
        };
        run.put_back(back.clone());
        assert_eq!(run.take_stops(), [back], "it did not start");
        assert!(post.texts("idle").is_empty(), "it was not woken for it");
        assert_eq!(post.texts("waits"), ["save"]);
        assert!(run.holds_project("x") && run.refuses_prompt("idle"));
    }

    #[test]
    fn a_pause_that_is_off_tells_only_the_agents_that_read_of_it_and_is_forgotten() {
        let (t, run) = (Instant::now(), PauseRun::default());
        let post = Post::with(&["read", "unread"]);
        run.open(ask("p1"), t).unwrap();
        let two = agents(&[("read", Turn::Runs), ("unread", Turn::Runs)]);
        run.look(two.clone(), &post, nobody, t);
        post.read("read");
        assert!(run.any() && run.holds_agent("read"));
        run.change("p1", Pause::cancel).unwrap();
        assert!(!run.holds_project("x"), "at once, not at the next look");
        let out = run.look(two.clone(), &post, nobody, t);
        assert_eq!(out[0].1, Phase::Off(Why::Cancelled));
        assert_eq!(post.texts("read"), ["save", "go on"]);
        assert!(post.texts("unread").is_empty());
        assert_eq!(run.changes(no_code, t, 0).len(), 1);
        assert!(!run.any() && run.look(two, &post, nobody, t).is_empty());
        assert_eq!(run.change("p1", Pause::cancel), Err(Gone));
        assert_eq!(run.end("p1").unwrap().phase(), PhaseSaid::Cancelled);
        assert_eq!(run.end("p2"), None);
        assert_eq!(run.open(ask("p2"), t), Ok(true));
    }

    #[test]
    fn a_finished_pause_is_forgotten_once_its_agents_went_on() {
        let (t, run) = (Instant::now(), PauseRun::default());
        let post = Post::with(&["a"]);
        run.open(ask("p1"), t).unwrap();
        run.look(agents(&[("a", Turn::Runs)]), &post, nobody, t);
        run.change("p1", Pause::stop_now).unwrap();
        run.look(agents(&[("a", Turn::Runs)]), &post, nobody, t);
        assert_eq!(run.take_stops().len(), 1);
        run.stopped("p1", "a", Some(Row::Paused));
        run.finish("p1", t);
        run.look(BTreeMap::new(), &post, |p, a| p == "p1" && a == "a", t);
        assert_eq!(run.rows("p1"), [("a".to_string(), Row::Paused)]);
        run.changes(no_code, t, 0);
        run.look(agents(&[("a", Turn::Runs)]), &post, nobody, t);
        let last = run.changes(no_code, t, 0);
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].phase(), PhaseSaid::Done);
        assert_eq!(states(&last[0]), [("a", RowState::Resumed)]);
        assert!(!run.any());
    }

    fn no_code(_: &str, _: &str) -> String {
        String::new()
    }

    fn states(p: &AgentsPauseChanged) -> Vec<(&str, RowState)> {
        let rows = p.rows.iter();
        rows.map(|r| (r.agent_id.as_str(), r.state())).collect()
    }

    #[test]
    fn a_change_is_said_once_and_not_because_the_clocks_run_apart() {
        let (t, run) = (Instant::now(), PauseRun::default());
        let post = Post::with(&["a"]);
        let at = |s: u64| (t + Duration::from_secs(s), 1_000_000 + s * 1000);
        run.open(ask("p1"), t).unwrap();
        run.look(agents(&[("a", Turn::Runs)]), &post, nobody, t);
        let (now, ms) = at(0);
        let first = run.changes(no_code, now, ms);
        let is = AgentsPauseChanged {
            pause_id: "p1".into(),
            project_id: String::new(),
            phase: PhaseSaid::Waiting as i32,
            ends_at_ms: 1_300_000,
            after_restart: After::GoOn as i32,
            person_id: "p".into(),
            person_name: String::new(),
            rows: vec![AgentsPauseRow {
                agent_id: "a".into(),
                state: RowState::WrappingUp as i32,
                code: String::new(),
            }],
        };
        assert_eq!(first, [is]);
        let (now, ms) = at(60);
        assert!(run.changes(no_code, now, ms + 1_999).is_empty());
        // Somebody set the clock: the end is another time of day now.
        let moved = run.changes(no_code, now, ms + 3_600_000);
        assert_eq!(moved[0].ends_at_ms, 1_300_000 + 3_600_000);

        run.change("p1", |p| p.wait_longer(Duration::from_secs(60), now))
            .unwrap();
        assert_eq!(run.changes(no_code, now, ms)[0].ends_at_ms, 1_360_000);
        run.change("p1", Pause::cancel).unwrap();
        let answer = run.view("p1", no_code, now, ms).unwrap();
        assert_eq!(answer.phase(), PhaseSaid::Cancelled);
        run.look(agents(&[("a", Turn::Runs)]), &post, nobody, now);
        let mut last = run.changes(no_code, now, ms);
        assert_eq!((last.pop(), last.len()), (Some(answer), 0));
        assert!(run.changes(no_code, now, ms).is_empty());
        assert!(run.views(no_code, now, ms).is_empty());
    }

    #[test]
    fn a_kept_pause_says_why_an_agent_did_not_come_back_and_resumes_of_two_projects_wait_for_each_other(
    ) {
        let (t, run) = (Instant::now(), PauseRun::default());
        run.restore([("p1", "a", true), ("p1", "b", true)], t);
        let code = |pause: &str, agent: &str| format!("{pause}.{agent}");
        let all = run.views(code, t, 5);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].phase(), all[0].ends_at_ms), (PhaseSaid::Paused, 0));
        assert_eq!(all[0].after_restart(), After::GoOn);
        assert_eq!(all[0].rows[1].code, "p1.b");

        let resume = |project: &str| Resume {
            pause: "p1".into(),
            project: Some(project.into()),
            by_itself: false,
        };
        assert_eq!(run.ask_resume("p2", None), Err(Gone));
        assert_eq!(run.ask_resume("p1", Some("x")), Ok(true));
        assert_eq!(run.ask_resume("p1", Some("x")), Ok(false));
        assert_eq!(run.ask_resume("p1", Some("y")), Ok(true));
        assert_eq!(run.take_resumes(), [resume("x")]);
        assert!(run.take_resumes().is_empty());
        assert_eq!(run.ask_resume("p1", Some("x")), Ok(false), "under way");
        run.resumed("p1");
        assert_eq!(run.take_resumes(), [resume("y")]);
    }

    /// Its rate used up, a mailbox takes nothing for a while: the agent that read "save your work" still learns that it is over.
    #[test]
    fn an_agent_that_could_not_be_told_of_the_end_is_told_later_for_a_while() {
        let (t, run) = (Instant::now(), PauseRun::default());
        let post = Post::with(&["a", "b", "ended"]);
        run.open(ask("p1"), t).unwrap();
        let all = agents(&[("a", Turn::Runs), ("b", Turn::Runs), ("ended", Turn::Runs)]);
        run.look(all.clone(), &post, nobody, t);
        for a in ["a", "b", "ended"] {
            post.read(a);
        }
        run.change("p1", Pause::cancel).unwrap();
        post.full.set(true);
        run.look(all, &post, nobody, t);
        assert!(run.any() && !run.holds_project("x"), "it holds nothing");
        let two = agents(&[("a", Turn::Runs), ("b", Turn::Runs)]);
        run.look(two.clone(), &post, nobody, t);
        assert_eq!(post.texts("a"), ["save"]);
        post.full.set(false);
        run.look(two.clone(), &post, nobody, t + OFF_TRIES / 2);
        for a in ["a", "b"] {
            assert_eq!(post.texts(a), ["save", "go on"]);
        }
        assert_eq!(post.texts("ended"), ["save"]);
        run.changes(no_code, t, 0);
        assert!(!run.any(), "once");

        run.open(ask("p2"), t).unwrap();
        run.look(two.clone(), &post, nobody, t);
        post.read("a");
        run.change("p2", Pause::cancel).unwrap();
        post.full.set(true);
        run.look(two.clone(), &post, nobody, t);
        assert!(run.any());
        run.look(two, &post, nobody, t + OFF_TRIES);
        run.changes(no_code, t, 0);
        assert!(!run.any(), "not for ever");
    }
}
