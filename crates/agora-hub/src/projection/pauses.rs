//! ADR-0210: a machine's pauses and its paused agents, as that machine says them. Nothing of it comes from another machine.
use super::{plain_agent_id, qualified, View};
use agora_protocol::v1::{AgentExited, AgentsPauseChanged, AgentsPausePhase, AgentsPauseRowState};
use prost::Message;

/// The most a node has at a time, and the most rows one of them says.
const PAUSES: usize = 8;
const ROWS: usize = 512;
/// The most bytes one machine's pauses take: every window's snapshot carries them.
const BYTES: usize = 64 * 1024;
/// A device's or a person's id.
const PERSON: usize = 128;

/// A paused agent ([`super::AgentView::paused`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PausedView {
    /// When its pause's stop was said; the same agent said paused again by the same pause keeps the time.
    pub at_ms: u64,
    pub pause_id: String,
    /// Why it did not come back when that was tried; empty: not tried, or it is tried now.
    pub code: String,
}

/// How long a paused agent's locks stay its own after its stop, and its tasks (ADR-0210 section 7).
pub(crate) const LOCKS_KEPT_MS: u64 = 2 * 60 * 60 * 1000;
const TASKS_KEPT_MS: u64 = 7 * 24 * 60 * 60 * 1000;

impl PausedView {
    pub(crate) fn holds_tasks(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.at_ms) < TASKS_KEPT_MS
    }

    pub(super) fn of(e: &AgentExited, before: Option<Self>, at_ms: u64) -> Option<Self> {
        if !e.paused || !id_ok(&e.pause_id) {
            return None;
        }
        Some(
            before
                .filter(|b| b.pause_id == e.pause_id)
                .unwrap_or_else(|| Self {
                    at_ms,
                    pause_id: e.pause_id.clone(),
                    code: String::new(),
                }),
        )
    }
}

fn id_ok(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// A stable error code: words, dots and underscores.
fn code_ok(code: &str) -> bool {
    code.len() <= 64
        && code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'_' || b == b'.')
}

pub(crate) fn valid(p: &AgentsPauseChanged) -> bool {
    id_ok(&p.pause_id)
        && AgentsPausePhase::try_from(p.phase).is_ok_and(|x| x != AgentsPausePhase::Unspecified)
        && p.person_id.len() <= PERSON
        && !p.person_id.chars().any(char::is_control)
        && p.rows.len() <= ROWS
        && p.rows
            .iter()
            .all(|r| plain_agent_id(&r.agent_id) && code_ok(&r.code))
}

/// Nobody is held by it any more, and nobody waits in it.
pub(crate) fn over(p: &AgentsPauseChanged) -> bool {
    matches!(
        p.phase(),
        AgentsPausePhase::Cancelled | AgentsPausePhase::Unanswered | AgentsPausePhase::Done
    )
}

impl View {
    /// The pause as `node` says it now takes the place of what it said before; one that is over goes.
    pub(super) fn pause_changed(&mut self, node: &str, p: &AgentsPauseChanged) {
        if !valid(p) {
            return;
        }
        let Some(n) = self.nodes.get_mut(node).filter(|n| !n.forgotten) else {
            return;
        };
        let at = n.pauses.iter().position(|o| o.pause_id == p.pause_id);
        match (at, over(p)) {
            (Some(i), true) => drop(n.pauses.remove(i)),
            (Some(i), false) => n.pauses[i] = p.clone(),
            (None, false) if n.pauses.len() < PAUSES => n.pauses.push(p.clone()),
            (None, _) => {}
        }
        // No machine whose agents have plain ids comes near it. The pause itself stays, so a person can still end it.
        if n.pauses.iter().map(Message::encoded_len).sum::<usize>() > BYTES {
            n.pauses.iter_mut().for_each(|p| p.rows.clear());
        }
        for r in &p.rows {
            let agent = self.agents.get_mut(&qualified(node, &r.agent_id));
            let agent = agent.filter(|a| a.node_id == node);
            if let Some(is) = agent
                .and_then(|a| a.paused.as_mut())
                .filter(|is| is.pause_id == p.pause_id)
            {
                is.code = match r.state() {
                    AgentsPauseRowState::Paused => r.code.clone(),
                    _ => String::new(),
                };
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::projection::{
        snap,
        tests::{ev, started},
        NodeView,
    };
    use agora_protocol::v1::{event::Body, AgentsPauseRow, NodeOnline};
    use AgentsPausePhase as Phase;
    use AgentsPauseRowState as Is;

    fn pause(id: &str, phase: Phase, rows: &[(&str, Is, &str)]) -> Body {
        let row = |(agent, state, code): &(&str, Is, &str)| AgentsPauseRow {
            agent_id: (*agent).into(),
            state: *state as i32,
            code: (*code).into(),
        };
        Body::AgentsPauseChanged(AgentsPauseChanged {
            pause_id: id.into(),
            phase: phase as i32,
            rows: rows.iter().map(row).collect(),
            ..Default::default()
        })
    }

    fn stopped(agent: &str, pause: &str) -> Body {
        Body::AgentExited(AgentExited {
            agent_id: agent.into(),
            exit_code: i32::MIN,
            restartable: true,
            resumable: true,
            paused: !pause.is_empty(),
            pause_id: pause.into(),
        })
    }

    fn ids(v: &View) -> Vec<&str> {
        let all = &v.nodes["n1"].pauses;
        all.iter().map(|p| p.pause_id.as_str()).collect()
    }

    #[test]
    fn a_machines_pauses_are_kept_as_it_said_them_last_until_they_are_over_or_it_starts_again() {
        let mut v = View::default();
        for n in ["n1", "n2"] {
            v.nodes.insert(n.into(), NodeView::unknown(true));
        }
        v.apply(&ev("n1", 1, pause("p-1", Phase::Waiting, &[])));
        v.apply(&ev("n2", 1, pause("p-1", Phase::Paused, &[])));
        v.apply(&ev("n1", 2, pause("p-2", Phase::Waiting, &[])));
        v.apply(&ev("n1", 3, pause("p-1", Phase::Paused, &[])));
        assert_eq!(ids(&v), ["p-1", "p-2"]);
        assert_eq!(v.nodes["n1"].pauses[0].phase(), Phase::Paused);
        for (i, over) in [Phase::Cancelled, Phase::Unanswered, Phase::Done]
            .into_iter()
            .enumerate()
        {
            let seq = 10 + 2 * i as u64;
            v.apply(&ev("n1", seq, pause("p-1", Phase::Waiting, &[])));
            v.apply(&ev("n1", seq + 1, pause("p-1", over, &[])));
            assert_eq!(ids(&v), ["p-2"]);
        }
        for i in 0..20 {
            v.apply(&ev(
                "n1",
                20 + i,
                pause(&format!("q-{i}"), Phase::Paused, &[]),
            ));
        }
        assert_eq!(ids(&v).len(), PAUSES);
        let long = "a".repeat(120);
        let many: Vec<_> = (0..500).map(|_| (long.as_str(), Is::Paused, "")).collect();
        for (i, id) in ["p-2", "q-0"].into_iter().enumerate() {
            v.apply(&ev("n1", 45 + i as u64, pause(id, Phase::Waiting, &many)));
        }
        assert_eq!(ids(&v).len(), PAUSES);
        assert!(v.nodes["n1"].pauses.iter().all(|p| p.rows.is_empty()));
        // None of these is one a node sends.
        v.apply(&ev("n1", 50, pause("p-2", Phase::Unspecified, &[])));
        v.apply(&ev(
            "n1",
            51,
            pause("p-2", Phase::Paused, &[("a", Is::Paused, "Type yes")]),
        ));
        assert_eq!(v.nodes["n1"].pauses[0].phase(), Phase::Waiting);
        let restored = snap::get_view(&snap::put_view(&v)).unwrap();
        let shown = crate::server::snapshot_of(&restored, 0).nodes;
        assert_eq!(shown[0].agents_pause, v.nodes["n1"].pauses);
        let start = NodeOnline {
            node_id: "n1".into(),
            ..Default::default()
        };
        v.apply(&ev("n1", 60, Body::NodeOnline(start)));
        assert!(ids(&v).is_empty() && v.nodes["n2"].pauses.len() == 1);
    }

    #[test]
    fn a_paused_agent_says_its_pause_and_why_it_waits_until_it_starts_or_ends_otherwise() {
        let mut v = View::default();
        for n in ["n1", "n2"] {
            v.nodes.insert(n.into(), NodeView::unknown(true));
        }
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, stopped("a", "p-1")));
        let at = v.agents["n1/a"].paused.clone().unwrap().at_ms;
        let refused = [("a", Is::Paused, "agent.folder_changed")];
        // Neither another machine's word nor another pause's is about it.
        v.apply(&ev("n2", 1, pause("p-1", Phase::Paused, &refused)));
        v.apply(&ev("n1", 3, pause("p-2", Phase::Paused, &refused)));
        assert_eq!(v.agents["n1/a"].paused.as_ref().unwrap().code, "");
        v.apply(&ev("n1", 4, pause("p-1", Phase::Paused, &refused)));
        v.apply(&ev("n1", 5, stopped("a", "p-1")));
        let shown = crate::server::snapshot_of(&v, 0).agents.remove(0);
        assert_eq!(
            (shown.paused_at_ms, shown.pause_id, shown.pause_code),
            (at, "p-1".to_string(), "agent.folder_changed".to_string())
        );
        v.apply(&ev(
            "n1",
            6,
            pause("p-1", Phase::Paused, &[("a", Is::Paused, "")]),
        ));
        assert_eq!(v.agents["n1/a"].paused.as_ref().unwrap().code, "");
        v.apply(&ev("n1", 7, started("a")));
        assert_eq!(v.agents["n1/a"].paused, None);
        v.apply(&ev("n1", 8, stopped("a", "p-1")));
        v.apply(&ev("n1", 9, stopped("a", "")));
        assert_eq!(v.agents["n1/a"].paused, None, "a person's own stop");
    }
}
