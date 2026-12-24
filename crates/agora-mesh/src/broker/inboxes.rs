//! What waits for each agent: its ordinary inbox, its durable items (ADR-0109) and the numbers of durable items still being written.
//!
//! The fields are private to this file, so nothing can be put in an inbox past [`Inboxes::let_in`] (t-13368): whatever can give an
//! agent something new to read goes through that one function, the end of a hold too.
use super::*;

#[derive(Clone, Default)]
pub(super) struct Inboxes {
    ordinary: BTreeMap<AgentId, VecDeque<Message>>,
    durable: BTreeMap<AgentId, BTreeMap<u64, Arc<Message>>>,
    /// t-10672: the numbers of durable items the node is writing for each agent outside the broker's lock, each with when its write
    /// began (and whether that write was already said to be slow). Nothing numbered above an agent's lowest one is handed out or
    /// counted as unread until it is published or let go ([`Mesh::hold_durable`]).
    holds: BTreeMap<AgentId, BTreeMap<u64, (u64, bool)>>,
    /// See [`Mesh::on_arrival`].
    arrival: Option<OnArrival>,
}

impl Inboxes {
    /// The one way in: `change` may give `agent` something new to read.
    /// It may be called for nothing new (an inbox put back as it was), and is never forgotten for something new.
    fn let_in(&mut self, agent: &AgentId, change: impl FnOnce(&mut Self)) {
        change(self);
        self.tell(agent);
    }

    /// Only after the change, under the broker's lock: whoever is woken takes that lock to look, so it finds what it was woken for.
    fn tell(&self, agent: &AgentId) {
        if let Some(tell) = &self.arrival {
            tell(agent);
        }
        #[cfg(test)]
        LET_IN.with_borrow_mut(|all| all.push((agent.clone(), self.newest(agent))));
    }

    pub(super) fn on_arrival(&mut self, tell: OnArrival) {
        self.arrival = Some(tell);
    }

    /// Puts `m` at the end of `agent`'s ordinary inbox, the oldest item dropped past `capacity`.
    pub(super) fn push(&mut self, agent: &AgentId, m: Message, capacity: usize) {
        debug_assert!(INBOX_KINDS.contains(&m.kind), "{} is not listed", m.kind);
        self.let_in(agent, |all| {
            let inbox = all.ordinary.entry(agent.clone()).or_default();
            inbox.push_back(m);
            while inbox.len() > capacity {
                inbox.pop_front();
            }
        });
    }

    /// `agent`'s ordinary inbox is `messages` from now on.
    pub(super) fn set_ordinary(&mut self, agent: &AgentId, messages: VecDeque<Message>) {
        self.let_in(agent, |all| {
            all.ordinary.insert(agent.clone(), messages);
        });
    }

    /// `agent`'s durable items are `messages` from now on.
    pub(super) fn set_durable(&mut self, agent: &AgentId, messages: BTreeMap<u64, Arc<Message>>) {
        self.let_in(agent, |all| {
            if messages.is_empty() {
                all.durable.remove(agent);
            } else {
                all.durable.insert(agent.clone(), messages);
            }
        });
    }

    /// The durable item `number` is written: its hold ends and `agent` may read it.
    pub(super) fn publish(&mut self, agent: &AgentId, number: u64, m: Message) {
        debug_assert!(INBOX_KINDS.contains(&m.kind), "{} is not listed", m.kind);
        self.let_in(agent, |all| {
            all.end_hold(agent, number);
            all.durable
                .entry(agent.clone())
                .or_default()
                .insert(number, Arc::new(m));
        });
    }

    /// The durable item `number` is not coming: what was held back behind it may be read.
    pub(super) fn release(&mut self, agent: &AgentId, number: u64) {
        self.let_in(agent, |all| all.end_hold(agent, number));
    }

    fn end_hold(&mut self, agent: &AgentId, number: u64) {
        if let Some(holds) = self.holds.get_mut(agent) {
            holds.remove(&number);
            if holds.is_empty() {
                self.holds.remove(agent);
            }
        }
    }

    // ---- what gives nobody anything new ----

    pub(super) fn ordinary(&self, agent: &AgentId) -> Option<&VecDeque<Message>> {
        self.ordinary.get(agent)
    }

    pub(super) fn durable(&self, agent: &AgentId) -> Option<&BTreeMap<u64, Arc<Message>>> {
        self.durable.get(agent)
    }

    /// `agent` has an ordinary inbox, an empty one when it had none.
    pub(super) fn open(&mut self, agent: &AgentId) {
        self.ordinary.entry(agent.clone()).or_default();
    }

    pub(super) fn take_ordinary(&mut self, agent: &AgentId) -> VecDeque<Message> {
        self.ordinary.remove(agent).unwrap_or_default()
    }

    pub(super) fn take_all_ordinary(&mut self) -> BTreeMap<AgentId, VecDeque<Message>> {
        std::mem::take(&mut self.ordinary)
    }

    pub(super) fn drop_durable(&mut self, agent: &AgentId) {
        self.durable.remove(agent);
    }

    pub(super) fn remove_at(&mut self, agent: &AgentId, at: usize) {
        if let Some(inbox) = self.ordinary.get_mut(agent) {
            inbox.remove(at);
        }
    }

    pub(super) fn retain_ordinary(&mut self, agent: &AgentId, keep: impl FnMut(&Message) -> bool) {
        if let Some(inbox) = self.ordinary.get_mut(agent) {
            inbox.retain(keep);
        }
    }

    pub(super) fn retain_durable(&mut self, mut keep: impl FnMut(u64, &Message) -> bool) {
        self.durable.retain(|_, inbox| {
            inbox.retain(|number, m| keep(*number, m));
            !inbox.is_empty()
        });
    }

    pub(super) fn hold(&mut self, agent: &AgentId, number: u64, now_ms: u64) {
        self.holds
            .entry(agent.clone())
            .or_default()
            .insert(number, (now_ms, false));
    }

    /// The highest number `agent` may be handed or counted now (every number when nothing is held for it).
    pub(super) fn ceiling(&self, agent: &AgentId) -> u64 {
        self.holds
            .get(agent)
            .and_then(|holds| holds.keys().next())
            .map_or(u64::MAX, |lowest| lowest.saturating_sub(1))
    }

    /// The number of the newest message `agent` may be handed now, 0 when there is none.
    pub(super) fn newest(&self, agent: &AgentId) -> u64 {
        let ordinary = self
            .ordinary(agent)
            .into_iter()
            .flatten()
            .filter_map(|m| inbox_message_number(&m.id))
            .next_back()
            .unwrap_or(0);
        let durable = self
            .durable(agent)
            .and_then(|d| d.keys().next_back().copied())
            .unwrap_or(0);
        // t-10672: never past a durable item still being written (a cursor taken from this would skip it).
        ordinary.max(durable).min(self.ceiling(agent))
    }

    /// See [`Mesh::slow_durable_holds`].
    pub(super) fn slow_holds(
        &mut self,
        now_ms: u64,
        older_than_ms: u64,
    ) -> Vec<(AgentId, u64, u64)> {
        let mut slow = Vec::new();
        for (agent, holds) in &mut self.holds {
            for (number, (since, told)) in holds.iter_mut() {
                let age = now_ms.saturating_sub(*since);
                if !*told && age >= older_than_ms {
                    *told = true;
                    slow.push((agent.clone(), *number, age));
                }
            }
        }
        slow
    }
}

#[cfg(test)]
thread_local! {
    /// Whom [`Inboxes::tell`] told of, on this test's thread, and the newest message there was to read in that moment.
    static LET_IN: std::cell::RefCell<Vec<(AgentId, u64)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(super) fn take_let_in() -> Vec<(AgentId, u64)> {
    LET_IN.take()
}
