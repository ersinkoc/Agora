//! ADR-0197 §2. Local job completions never enter the event stream, the
//! remote outbox, or the queue of items that may resume a dormant run.
use super::*;
use agora_core::team::AgentIdentity;

pub(super) const KIND: &str = "job_done";
const KEPT: usize = 20;
const NODE_PENDING: usize = 256;

#[derive(Clone, Default)]
pub(super) struct JobMail {
    pub(super) bound: BTreeMap<AgentId, AgentIdentity>,
    // Bounded both per ledger identity and for the node as a whole.
    pending: VecDeque<(AgentIdentity, Message)>,
}

fn job_id(body: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(body).ok()?["job_id"]
        .as_str()
        .map(str::to_owned)
}

impl JobMail {
    fn keep(&mut self, owner: AgentIdentity, message: Message) {
        let mine = |(who, _): &(AgentIdentity, Message)| who == &owner;
        if self.pending.iter().filter(|item| mine(item)).count() >= KEPT {
            if let Some(oldest) = self.pending.iter().position(mine) {
                self.pending.remove(oldest);
            }
        }
        self.pending.push_back((owner, message));
        if self.pending.len() > NODE_PENDING {
            // Evict the oldest item among the largest queues. A busy agent
            // cannot push a quieter agent's only completion out of the ring.
            let mut sizes = BTreeMap::new();
            for (who, _) in &self.pending {
                *sizes.entry(who).or_insert(0usize) += 1;
            }
            let largest = sizes.values().max();
            if let Some(oldest) = self
                .pending
                .iter()
                .position(|(who, _)| sizes.get(who) == largest)
            {
                self.pending.remove(oldest);
            }
        }
    }
}

impl Mesh {
    /// Called by the node with its ledger identity when a run starts or resumes.
    /// A reused name never inherits the previous agent's output.
    pub fn bind_job_inbox(&mut self, owner: AgentIdentity) {
        let agent = &owner.agent;
        if !self.agents.contains_key(agent) {
            return;
        }
        if self.job_mail.bound.get(agent) != Some(&owner) {
            if self.job_mail.bound.contains_key(agent) {
                self.forget_job_inbox(agent);
            }
            self.job_mail.bound.insert(agent.clone(), owner.clone());
        }
        // Filed all together or kept all: each one filed takes an id, so one that ran out half-way would be dropped.
        let waiting = self
            .job_mail
            .pending
            .iter()
            .filter(|(who, _)| who == &owner)
            .count();
        let open = self.ids_open(u64::try_from(waiting).unwrap_or(u64::MAX));
        let mut held = Vec::new();
        self.job_mail.pending.retain(|(who, msg)| {
            if who == &owner {
                if open {
                    held.push(msg.clone());
                    return false;
                }
                return true;
            }
            who.agent != *agent
        });
        // Reissue with a fresh number so even a restored read mark and
        // earlier arrivals on this run cannot hide the completion.
        for message in held {
            self.job_done(owner.clone(), message.body, message.at_ms);
        }
    }

    /// Keep only unread job completions when a run gives up its ordinary inbox.
    pub(super) fn unbind_job_inbox(&mut self, agent: &AgentId) {
        let Some(owner) = self.job_mail.bound.remove(agent) else {
            return;
        };
        let mark = self.read_marks.get(agent);
        for m in self
            .inboxes
            .ordinary(agent)
            .into_iter()
            .flatten()
            .filter(|m| m.kind == KIND)
        {
            if inbox_message_number(&m.id)
                .is_some_and(|n| mark.is_none_or(|k| n > k.upto && !k.also.contains(&n)))
            {
                self.job_mail.keep(owner.clone(), m.clone());
            }
        }
    }

    pub fn forget_job_inbox(&mut self, agent: &AgentId) {
        self.job_mail.bound.remove(agent);
        self.job_mail.pending.retain(|(who, _)| who.agent != *agent);
        self.inboxes.retain_ordinary(agent, |m| m.kind != KIND);
    }

    /// Only the node's runner calls this, after matching the ledger identity and
    /// redacting the structured body. Network posts have no way to set this kind.
    pub fn job_done(&mut self, owner: AgentIdentity, body: String, now_ms: u64) {
        if body.len() > self.limits.max_body_bytes || !self.message_ids_open() {
            return;
        }
        if matches!(self.job_mail.bound.get(&owner.agent), Some(who) if who != &owner) {
            return;
        }
        let Some(job) = job_id(&body) else { return };
        let same = |m: &Message| m.kind == KIND && job_id(&m.body).as_ref() == Some(&job);
        if self
            .inboxes
            .ordinary(&owner.agent)
            .is_some_and(|inbox| inbox.iter().any(same))
            || self
                .job_mail
                .pending
                .iter()
                .any(|(who, m)| who == &owner && same(m))
        {
            return;
        }
        let m = Message {
            id: self.id("m"),
            provenance: Provenance {
                from: AgentId::new("node:jobs"),
                kind: "node".into(),
                node: owner.node.as_str().into(),
                project: String::new(),
                name: String::new(),
            },
            to: owner.agent.as_str().into(),
            body,
            refs: Vec::new(),
            at_ms: now_ms,
            reply_to: None,
            kind: KIND,
            task_acceptance: None,
            remote: None,
            post_id: None,
            broadcast: None,
        };
        match self.job_mail.bound.get(&owner.agent) {
            Some(who) if who == &owner => self.file_job(m),
            Some(_) => (),
            None => self.job_mail.keep(owner, m),
        }
    }

    fn file_job(&mut self, m: Message) {
        let agent = AgentId::new(&m.to);
        let jobs = |m: &&Message| m.kind == KIND;
        let first = self.inboxes.ordinary(&agent).and_then(|inbox| {
            let full = inbox.iter().filter(jobs).count() >= KEPT;
            full.then(|| inbox.iter().position(|m| m.kind == KIND))?
        });
        if let Some(at) = first {
            self.inboxes.remove_at(&agent, at);
        }
        self.inboxes.push(&agent, m, self.limits.inbox_capacity);
    }
}
