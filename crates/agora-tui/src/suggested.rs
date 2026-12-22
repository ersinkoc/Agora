//! ADR-0088 (t-11018): a machine's preview suggestion, said in the terminal client's footer. A terminal cannot show a web page, so the
//! line names who started a server, on which port and machine, and sends the person to the window's Preview (the web's card,
//! `apps/web/src/components/PreviewPane.tsx`, with the same words). It opens nothing.
//!
//! Pure: the suggestion as the session kept it ([`Suggested`]), the repeat rule ([`Said`]) and the line ([`line`]). The caller owns the
//! clock and the footer.
//!
//! The agent's note is never shown here: it is untrusted text (ADR-0088), and the window shows it with the card. Its presence only
//! picks the wording, as in the window.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use agora_i18n::{key, Arg};
use agora_protocol::v1::Snapshot;

use crate::render::Text;

/// One suggestion as its machine sent it after the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggested {
    /// The machine that sent it (the event's producer).
    pub node: String,
    /// The machine's own agent id (`agent-7`); empty when no agent is named.
    pub agent_id: String,
    pub port: u32,
    /// The agent gave a note with it.
    pub noted: bool,
}

/// At most this many suggestions wait for the console (a machine cannot make the client's memory grow; the node says each port at
/// most once a minute, ADR-0088 Amendment B).
pub const MAX_WAITING: usize = 16;

/// A suggestion for a machine and port said within this long is not said again. The node lets one repeat through in its minute when
/// it brings the agent's note (the window then keeps one card with the note); here the line has said it already.
pub const REPEAT_QUIET: Duration = Duration::from_secs(60);

/// At most this many machine and port pairs are remembered for [`REPEAT_QUIET`]; past it a suggestion is still said, only not kept.
const MAX_REMEMBERED: usize = 256;

/// The machine and port pairs said lately.
#[derive(Debug, Default)]
pub struct Said {
    at: HashMap<(String, u32), Instant>,
}

impl Said {
    /// One free footer slot. Skip repeats without consuming the next distinct suggestion.
    pub(crate) fn next_for_footer(
        &mut self,
        waiting: &mut VecDeque<Suggested>,
        now: Instant,
    ) -> Option<Suggested> {
        while let Some(s) = waiting.pop_front() {
            if self.take(&s, now) {
                return Some(s);
            }
        }
        None
    }

    /// Whether to say this suggestion now; when it is, it is remembered.
    pub fn take(&mut self, s: &Suggested, now: Instant) -> bool {
        self.at
            .retain(|_, t| now.saturating_duration_since(*t) < REPEAT_QUIET);
        let key = (s.node.clone(), s.port);
        if self.at.contains_key(&key) {
            return false;
        }
        if self.at.len() < MAX_REMEMBERED {
            self.at.insert(key, now);
        }
        true
    }
}

/// The footer line for a suggestion: the agent by the name the tree shows, the machine by its name (its id when the snapshot does not
/// list it), and where to open it.
pub fn line(s: &Snapshot, x: &Suggested, t: Text<'_>) -> String {
    let machine = s
        .nodes
        .iter()
        .find(|n| n.node_id == x.node)
        .map_or(x.node.as_str(), crate::split::machine_name)
        .to_string();
    let port = ("port", Arg::Str(x.port.to_string()));
    if x.agent_id.is_empty() {
        return t(
            key!("tui-preview-suggested-machine"),
            &[port, ("machine", Arg::Str(machine))],
        );
    }
    let agent = crate::split::agent_label(s, &format!("{}/{}", x.node, x.agent_id));
    t(
        if x.noted {
            key!("tui-preview-suggested")
        } else {
            key!("tui-preview-suggested-started")
        },
        &[
            ("agent", Arg::Str(agent)),
            port,
            ("machine", Arg::Str(machine)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use agora_protocol::v1::{AgentSnapshot, NodeSnapshot};

    fn t(id: &str, args: &[(&str, Arg)]) -> String {
        let a: Vec<String> = args
            .iter()
            .map(|(k, v)| match v {
                Arg::Str(s) => format!("{k}={s}"),
                Arg::Num(n) => format!("{k}={n}"),
            })
            .collect();
        format!("{id}[{}]", a.join(","))
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            nodes: vec![NodeSnapshot {
                node_id: "n1".into(),
                hostname: "laptop".into(),
                ..Default::default()
            }],
            agents: vec![AgentSnapshot {
                agent_id: "n1/agent-3".into(),
                kind: "claude".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn suggested(node: &str, agent: &str, port: u32, noted: bool) -> Suggested {
        Suggested {
            node: node.into(),
            agent_id: agent.into(),
            port,
            noted,
        }
    }

    #[test]
    fn the_line_names_the_agent_the_port_and_the_machine() {
        let s = snapshot();
        let name = crate::split::agent_label(&s, "n1/agent-3");
        assert_eq!(
            line(&s, &suggested("n1", "agent-3", 5173, false), &t),
            format!("tui-preview-suggested-started[agent={name},port=5173,machine=laptop]")
        );
        assert_eq!(
            line(&s, &suggested("n1", "agent-3", 5173, true), &t),
            format!("tui-preview-suggested[agent={name},port=5173,machine=laptop]")
        );
    }

    #[test]
    fn a_machine_or_agent_the_snapshot_lacks_goes_by_its_id() {
        let s = snapshot();
        assert_eq!(
            line(&s, &suggested("n2", "agent-9", 8080, false), &t),
            "tui-preview-suggested-started[agent=agent-9,port=8080,machine=n2]"
        );
        assert_eq!(
            line(&s, &suggested("n1", "", 8080, true), &t),
            "tui-preview-suggested-machine[port=8080,machine=laptop]"
        );
    }

    #[test]
    fn a_machine_and_port_are_said_once_a_minute() {
        let mut said = Said::default();
        let at = Instant::now();
        let first = suggested("n1", "agent-3", 5173, false);
        assert!(said.take(&first, at));
        // The node's repeat with the agent's note, within the minute: said already.
        assert!(!said.take(
            &suggested("n1", "agent-3", 5173, true),
            at + Duration::from_secs(5)
        ));
        // Another port, or the same port on another machine, is its own.
        assert!(said.take(
            &suggested("n1", "agent-3", 3000, false),
            at + Duration::from_secs(5)
        ));
        assert!(said.take(
            &suggested("n2", "agent-3", 5173, false),
            at + Duration::from_secs(5)
        ));
        // A minute later it is said again.
        assert!(said.take(&first, at + REPEAT_QUIET));
    }

    #[test]
    fn two_servers_in_one_batch_get_separate_footer_lines() {
        let mut said = Said::default();
        let at = Instant::now();
        let first = suggested("n1", "agent-3", 4101, false);
        let second = suggested("n1", "agent-3", 4102, false);
        let mut waiting = VecDeque::from([
            first.clone(),
            suggested("n1", "agent-3", 4101, true),
            second.clone(),
        ]);
        assert_eq!(said.next_for_footer(&mut waiting, at), Some(first.clone()));
        assert_eq!(waiting.len(), 2);
        assert_eq!(said.at.len(), 1);
        assert_eq!(said.next_for_footer(&mut waiting, at), Some(second));
        waiting.push_back(first);
        assert_eq!(said.next_for_footer(&mut waiting, at), None);
        assert!(waiting.is_empty());
    }

    #[test]
    fn what_is_remembered_stays_bounded() {
        let mut said = Said::default();
        let at = Instant::now();
        for port in 1..=1000 {
            assert!(said.take(&suggested("n1", "", port, false), at));
        }
        assert_eq!(said.at.len(), MAX_REMEMBERED);
        assert!(said.take(&suggested("n1", "", 1001, false), at + REPEAT_QUIET));
        assert_eq!(said.at.len(), 1);
    }
}
