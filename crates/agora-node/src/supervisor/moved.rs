//! t-12337: an agent's conversation that its own tool moved in place. Claude Code 2.1.352 forked every running session into a new
//! transcript file at a login change, without a restart: the new file's rows carry its own `sessionId` and still name the launch id as
//! `session_id`, while the node, its ledger and the command line kept the launch id. `claude --resume <launch id>` then continues from
//! the fork point (measured on 2.1.353 with a synthetic pair: the turns after the fork are not loaded), so a restart, a take-up or a
//! Resume would lose the conversation since. The usage reader finds such a file off the supervision tick; [`Supervisor::note_moved_sessions`]
//! checks what it found against the node's own facts (plain data, no file) and records the move; a later resume of the held id
//! continues the moved one ([`Entry::resume_id`]). The live run keeps the held id, whatever its hooks report (not measured after such a
//! fork; the session ledger's `session_mismatch` flag would show it).
//!
//! A same-user process (an unconfined peer) can plant such a file in the agent's sessions folder and so choose what a later restart of
//! the agent resumes: the same reach as editing the held id's own transcript today (T79); a confined agent cannot write there. The node
//! never runs or follows the file's content: only its name, as a UUID, goes on the resume's command line.

use super::{AgentId, Supervisor};

/// What the usage reader found for one agent: a file of its kind's sessions that it reads as the agent's own (its lines name the agent's
/// folder), not named after the held id, whose newest own line (not a copy) names the held id as the run's session. Read off the
/// supervision tick; the supervisor only compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedFact {
    pub agent: AgentId,
    /// The id its lines name as the run's session: the agent's held id, or the fact is not for this run.
    pub held: String,
    /// The file's own id (its name, the program's `sessionId`).
    pub moved: String,
    /// When the file was last written (ms since the epoch): the newest of an agent's facts wins (a second move goes on from the first).
    pub modified_ms: u64,
}

impl Supervisor {
    /// t-12337: what the usage reader found, and the recorded moves whose file is gone (`(agent, moved id)`, judged by the caller off
    /// the lock: [`Self::moved_globs`]). For each agent in `looked_at`, the newest fact that holds is recorded as its moved
    /// conversation. A move is dropped only when its file is gone, never because the reader has no fact this time: a reader new after
    /// a node restart does not read an older file (agent-249). Returns the moves recorded now, `(agent, moved id, held id)`, for the
    /// audit line and the session ledger. A fact holds when:
    /// - the agent is a terminal agent of a kind whose id the node chooses (`[session] id_args`) and keeps sessions;
    /// - it names the agent's held id, and its own id is another id that may go on a command line and is a UUID;
    /// - no other agent holds its id (the node's check of the ledger, an interrupted agent's id, is the caller's).
    pub fn note_moved_sessions(
        &mut self,
        looked_at: &[AgentId],
        facts: &[MovedFact],
        gone: &[(AgentId, String)],
    ) -> Vec<(AgentId, String, String)> {
        for (id, moved) in gone {
            if let Some(entry) = self.agents.get_mut(id) {
                if entry.moved.as_ref().is_some_and(|(m, _)| m == moved) {
                    entry.moved = None;
                }
            }
        }
        let mut recorded = Vec::new();
        for id in looked_at {
            let newest = {
                // A fact for a file proven gone in the same look is never recorded (agent-249's M1').
                let holds = |f: &&MovedFact| {
                    !gone.iter().any(|(a, m)| a == id && m == &f.moved)
                        && &f.agent == id
                        && f.moved != f.held
                        && crate::session_files::argv_safe(&f.moved)
                        && crate::session_files::is_uuid(&f.moved)
                        && !self.session_held_elsewhere(id, &f.moved)
                        && self.agents.get(id).is_some_and(|e| {
                            e.agent.session.as_deref() == Some(f.held.as_str())
                                && self.node_chooses_session(&e.agent.kind)
                        })
                };
                facts
                    .iter()
                    .filter(holds)
                    .max_by(|a, b| {
                        a.modified_ms
                            .cmp(&b.modified_ms)
                            .then(a.moved.cmp(&b.moved))
                    })
                    .map(|f| (f.moved.clone(), f.held.clone()))
            };
            let (Some(entry), Some((moved, held))) = (self.agents.get_mut(id), newest) else {
                continue;
            };
            if entry.moved.as_ref() != Some(&(moved.clone(), held.clone())) {
                recorded.push((id.clone(), moved.clone(), held.clone()));
                entry.moved = Some((moved, held));
            }
        }
        recorded
    }

    /// t-12337: each recorded move still in force, and each id in `facts`, as `(agent, moved id, the glob of its kind's sessions for the
    /// agent's account)`, for the caller to look whether that file is gone, off the lock ([`crate::session_list::definitely_missing`]).
    pub fn moved_globs(&self, facts: &[MovedFact]) -> Vec<(AgentId, String, String)> {
        let glob = |id: &AgentId, kind: &str| {
            self.sessions_source(kind, &self.account_choice(Some(id)))
                .ok()
                .flatten()
                .map(|s| s.glob)
        };
        let mut out: Vec<(AgentId, String, String)> = self
            .agents
            .iter()
            .filter_map(|(id, e)| {
                let moved = e.moved_of_held()?;
                Some((id.clone(), moved.to_string(), glob(id, &e.agent.kind)?))
            })
            .collect();
        for f in facts {
            if out.iter().any(|(a, m, _)| a == &f.agent && m == &f.moved) {
                continue;
            }
            if let Some(g) = self
                .agents
                .get(&f.agent)
                .and_then(|e| glob(&f.agent, &e.agent.kind))
            {
                out.push((f.agent.clone(), f.moved.clone(), g));
            }
        }
        out
    }

    /// A kind whose session id the node chooses at its first launch (`[session] id_args`) and keeps for a resume.
    fn node_chooses_session(&self, kind: &str) -> bool {
        self.keeps_sessions(kind)
            && self
                .kinds
                .get(kind)
                .and_then(|k| k.manifest.session.as_ref())
                .is_some_and(|s| !s.id_args.is_empty())
    }
}
