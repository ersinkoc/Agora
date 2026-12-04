//! M8.9: the team chat and the map in the terminal client, as text. Both are pure functions of the hub's snapshot (render is pure,
//! AGENTS.md): the messages are the snapshot's newest ones (ADR-0103), folded as the web window folds them (`apps/web/src/net/view.ts`
//! `postMessage`: a message between two machines is recorded by both and shown once; a sender another machine names is shown with the
//! machine that said so), and the map is ADR-0129's picture as a tree: the hub, its machines by name, each machine's agents with their
//! helpers under them, and how many of the recent messages each agent sent or got. Agent text is untrusted: it is shown only as plain
//! text ([`crate::render::plain`]), one line at a time.

use std::collections::HashSet;

use agora_protocol::v1::{event::Body, AgentSnapshot, NodeSnapshot, Snapshot};

use crate::app::Row;

/// The most messages kept, as the web window (`MAX_MESSAGES`).
pub const MAX_MESSAGES: usize = 50;

/// One agent-to-agent message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// The sender's hub-wide id.
    pub from: String,
    /// The recipient's hub-wide id, or a channel (`#name`).
    pub to: String,
    pub body: String,
    pub at_ms: u64,
    /// A machine named another machine's agent as the sender, and neither that machine nor the hub confirmed it: the machine that said so.
    pub via: Option<String>,
    producer: String,
    paired: bool,
}

impl Message {
    /// The message went from one machine to another (a channel is no machine).
    pub fn between_machines(&self) -> bool {
        self.to.contains('/') && machine(&self.from) != machine(&self.to)
    }
}

fn machine(id: &str) -> &str {
    id.split_once('/').map_or(id, |(m, _)| m)
}

/// The snapshot's messages, oldest first, each once, at most [`MAX_MESSAGES`].
pub fn messages(s: &Snapshot) -> Vec<Message> {
    let mut entries: Vec<_> = s
        .recent_messages
        .iter()
        .filter(|p| p.pos <= s.pos)
        .collect();
    entries.sort_by_key(|p| p.pos);
    let mut folded = HashSet::new();
    let mut out: Vec<Message> = Vec::new();
    for p in entries {
        let Some(ev) = p.event.as_ref() else { continue };
        let Some(Body::MessagePosted(b)) = ev.body.as_ref() else {
            continue;
        };
        if !folded.insert(p.pos) {
            continue;
        }
        let producer = ev.producer_id.as_str();
        let q = |id: &str| format!("{producer}/{id}");
        let qualified = b.from_agent_id.contains('/');
        let from = if qualified {
            b.from_agent_id.clone()
        } else {
            q(&b.from_agent_id)
        };
        let vouched = !qualified || producer == "hub" || machine(&from) == producer;
        let to = if b.to.contains('/') || b.to.starts_with('#') {
            b.to.clone()
        } else {
            q(&b.to)
        };
        let m = Message {
            from,
            to,
            body: b.body.clone(),
            at_ms: ev.at_ms,
            via: (!vouched).then(|| producer.to_string()),
            producer: producer.to_string(),
            paired: false,
        };
        // Two copies nobody confirmed (a receiver's and one some other node wrote) never vouch for each other.
        if let Some(twin) = out.iter_mut().find(|x| {
            !x.paired
                && x.producer != m.producer
                && (vouched || x.via.is_none())
                && x.from == m.from
                && x.to == m.to
                && x.body == m.body
        }) {
            twin.paired = true;
            if vouched {
                twin.via = None;
            }
            continue;
        }
        out.push(m);
        if out.len() > MAX_MESSAGES {
            out.remove(0);
        }
    }
    out
}

/// ADR-0130: an accepted task as the hub's notice says it: the project's channel (owner) or this person's own (Amendment B). No
/// dispatcher or reviewer identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub notice_id: String,
    pub project_id: String,
    pub task_id: String,
    /// `#name`; empty for a personal notice.
    pub channel: String,
    pub personal: bool,
    pub accepted_ms: u64,
    pub created_ms: u64,
}

/// A notice as a team chat row: the board's task title (plain, one line; `None` when the snapshot has not got the task) and the
/// project's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeRow {
    pub channel: String,
    pub personal: bool,
    pub title: Option<String>,
    pub project: String,
    pub at_ms: u64,
}

/// The most notice rows of each sort (channel, personal) the team chat shows, as the web window.
pub const NOTICE_ROWS: usize = 5;

fn notice_rows(s: &Snapshot, notices: &[Notice], personal: bool) -> Vec<NoticeRow> {
    let mut list: Vec<&Notice> = notices.iter().filter(|n| n.personal == personal).collect();
    list.sort_by(|a, b| {
        b.accepted_ms
            .cmp(&a.accepted_ms)
            .then_with(|| b.created_ms.cmp(&a.created_ms))
            .then_with(|| b.notice_id.cmp(&a.notice_id))
    });
    list.into_iter()
        .take(NOTICE_ROWS)
        .map(|n| NoticeRow {
            channel: crate::board::one_line(&n.channel, 40),
            personal,
            title: s
                .tasks
                .iter()
                .find(|t| {
                    t.local_board_node_id.is_empty()
                        && t.project_id == n.project_id
                        && t.task_id == n.task_id
                })
                .map(|t| crate::board::one_line(&t.title, crate::board::TITLE_MAX)),
            project: crate::board::project_label(s, &n.project_id),
            at_ms: n.accepted_ms,
        })
        .collect()
}

/// What a line of the map stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Hub {
        machines: usize,
        agents: usize,
    },
    Machine {
        online: bool,
        presence: String,
    },
    Agent {
        needs_you: bool,
        running: bool,
        state: String,
        traffic: usize,
    },
}

/// One line of the map: the tree's lines before it (`lead`), the name, and what it stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapLine {
    pub lead: String,
    pub id: String,
    pub name: String,
    pub place: Place,
}

/// What the team chat and the map panels draw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    /// Oldest first.
    pub messages: Vec<Message>,
    pub map: Vec<MapLine>,
    /// The names messages are shown with, by hub-wide id (an agent not in the snapshot keeps its id).
    names: Vec<(String, String)>,
    /// When this was taken (ms since the Unix epoch): what a message's age counts from.
    pub now_ms: u64,
    /// ADR-0130: the newest channel notices, then the newest personal ones (each at most [`NOTICE_ROWS`]).
    pub notices: Vec<NoticeRow>,
}

impl Traffic {
    /// The panels' text for `s`; `rows` are the tree's rows (the names agents go by there), `presence` says how an offline machine
    /// was last seen, and `now_ms` is what a message's age counts from.
    pub fn of(
        s: &Snapshot,
        rows: &[Row],
        presence: &dyn Fn(&NodeSnapshot) -> String,
        now_ms: u64,
        notices: &[Notice],
    ) -> Self {
        let messages = messages(s);
        let name = |id: &str| -> String {
            rows.iter()
                .find(|r| !r.header && r.id == id)
                .map(|r| r.label.trim().trim_start_matches('↳').trim().to_string())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| crate::split::agent_label(s, id))
        };
        let traffic = |id: &str| {
            messages
                .iter()
                .filter(|m| m.from == id || m.to == id)
                .count()
        };
        let mut map = vec![MapLine {
            lead: String::new(),
            id: String::new(),
            name: String::new(),
            place: Place::Hub {
                machines: s.nodes.len(),
                agents: s.agents.len(),
            },
        }];
        let host = |n: &NodeSnapshot| {
            if n.hostname.is_empty() {
                n.node_id.clone()
            } else {
                n.hostname.clone()
            }
        };
        let mut nodes: Vec<&NodeSnapshot> = s.nodes.iter().collect();
        nodes.sort_by(|a, b| {
            host(a)
                .cmp(&host(b))
                .then_with(|| a.node_id.cmp(&b.node_id))
        });
        let orphans: Vec<&AgentSnapshot> = s
            .agents
            .iter()
            .filter(|a| !s.nodes.iter().any(|n| n.node_id == a.node_id))
            .collect();
        // Each branch under the hub: a machine with its agents, then the agents of machines the hub does not list.
        let mut branches: Vec<(Option<&NodeSnapshot>, Vec<&AgentSnapshot>)> = nodes
            .into_iter()
            .map(|n| {
                (
                    Some(n),
                    s.agents.iter().filter(|a| a.node_id == n.node_id).collect(),
                )
            })
            .collect();
        if !orphans.is_empty() {
            branches.push((None, orphans));
        }
        let count = branches.len();
        for (i, (node, mut agents)) in branches.into_iter().enumerate() {
            let last = i + 1 == count;
            let mut under = String::from(if last { "   " } else { "│  " });
            match node {
                Some(n) => map.push(MapLine {
                    lead: (if last { "└─ " } else { "├─ " }).into(),
                    id: n.node_id.clone(),
                    name: host(n),
                    place: Place::Machine {
                        online: n.online,
                        presence: if n.online { String::new() } else { presence(n) },
                    },
                }),
                // The hub's own agents line: no machine to name, so they hang right under the hub.
                None => under = String::new(),
            }
            agents.sort_by(|a, b| by_number(&a.agent_id).cmp(&by_number(&b.agent_id)));
            let ordered = crate::render::helper_order(&agents);
            for (j, (a, depth)) in ordered.iter().enumerate() {
                // The last of its siblings when no later agent sits at its depth before one shallower.
                let last_here = ordered[j + 1..]
                    .iter()
                    .find(|(_, d)| *d <= *depth)
                    .is_none_or(|(_, d)| *d < *depth);
                let mut lead = under.clone();
                for k in 0..*depth {
                    // A line continues at depth `k` while an agent at depth `k` follows before one shallower.
                    let goes_on = ordered[j + 1..]
                        .iter()
                        .take_while(|(_, d)| *d >= k)
                        .any(|(_, d)| *d == k);
                    lead.push_str(if goes_on { "│  " } else { "   " });
                }
                lead.push_str(if last_here { "└─ " } else { "├─ " });
                let row = rows.iter().find(|r| !r.header && r.id == a.agent_id);
                map.push(MapLine {
                    lead,
                    id: a.agent_id.clone(),
                    name: name(&a.agent_id),
                    place: Place::Agent {
                        needs_you: row.is_some_and(|r| r.needs_you),
                        running: a.running,
                        state: row.map(|r| r.state.clone()).unwrap_or_default(),
                        traffic: traffic(&a.agent_id),
                    },
                });
            }
        }
        let mut ids: Vec<&str> = messages
            .iter()
            .flat_map(|m| [m.from.as_str(), m.to.as_str()])
            .filter(|id| !id.starts_with('#'))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let names = ids
            .into_iter()
            .map(|id| {
                let known = s.agents.iter().any(|a| a.agent_id == id);
                (
                    id.to_string(),
                    if known { name(id) } else { id.to_string() },
                )
            })
            .collect();
        let mut rows = notice_rows(s, notices, false);
        rows.extend(notice_rows(s, notices, true));
        Traffic {
            messages,
            map,
            names,
            now_ms,
            notices: rows,
        }
    }

    /// The name `id` is shown by in the team chat, as plain text.
    pub fn name(&self, id: &str) -> String {
        crate::render::plain(
            self.names
                .iter()
                .find(|(k, _)| k == id)
                .map_or(id, |(_, n)| n.as_str()),
        )
        .replace('\n', " ")
    }
}

fn by_number(id: &str) -> (u64, &str) {
    let local = id.split_once('/').map_or(id, |(_, l)| l);
    let n = local
        .rsplit('-')
        .next()
        .and_then(|d| d.parse().ok())
        .unwrap_or(u64::MAX);
    (n, local)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{Event, MessagePosted, PositionedEvent};

    fn posted(pos: u64, producer: &str, from: &str, to: &str, body: &str) -> PositionedEvent {
        PositionedEvent {
            pos,
            event: Some(Event {
                producer_id: producer.into(),
                at_ms: pos * 1000,
                body: Some(Body::MessagePosted(MessagePosted {
                    message_id: format!("m{pos}"),
                    from_agent_id: from.into(),
                    to: to.into(),
                    body: body.into(),
                })),
                ..Default::default()
            }),
        }
    }

    fn agent(node: &str, id: &str, parent: &str) -> AgentSnapshot {
        AgentSnapshot {
            agent_id: format!("{node}/{id}"),
            node_id: node.into(),
            parent_agent_id: if parent.is_empty() {
                String::new()
            } else {
                format!("{node}/{parent}")
            },
            kind: "shell".into(),
            running: true,
            ..Default::default()
        }
    }

    fn node(id: &str, online: bool) -> NodeSnapshot {
        NodeSnapshot {
            node_id: id.into(),
            hostname: id.into(),
            online,
            ..Default::default()
        }
    }

    #[test]
    fn a_message_between_machines_is_shown_once_and_an_unconfirmed_sender_names_who_said_so() {
        let s = Snapshot {
            pos: 10,
            recent_messages: vec![
                // The sender's machine and the receiver's both record it: one message.
                posted(1, "n1", "agent-1", "n2/agent-2", "hello"),
                posted(2, "n2", "n1/agent-1", "agent-2", "hello"),
                // n3 names n1's agent: shown with n3 until n1 confirms.
                posted(3, "n3", "n1/agent-1", "agent-4", "spoof?"),
                // The same text sent twice stays two rows.
                posted(4, "n1", "agent-1", "#build", "done"),
                posted(5, "n1", "agent-1", "#build", "done"),
                // Past the snapshot's position: the live stream brings it, not the snapshot.
                posted(11, "n1", "agent-1", "#build", "later"),
                // A position seen twice is folded once.
                posted(5, "n1", "agent-1", "#build", "done"),
            ],
            ..Default::default()
        };
        let m = messages(&s);
        assert_eq!(m.len(), 4, "{m:?}");
        assert_eq!(
            (m[0].from.as_str(), m[0].to.as_str()),
            ("n1/agent-1", "n2/agent-2")
        );
        assert!(m[0].between_machines());
        assert_eq!(m[0].via, None);
        assert_eq!(m[1].to, "n3/agent-4");
        assert_eq!(m[1].via.as_deref(), Some("n3"));
        assert_eq!(m[2].to, "#build");
        assert!(!m[2].between_machines());
        assert_eq!(m[3].body, "done");
    }

    #[test]
    fn notices_are_the_newest_five_of_each_sort_with_the_boards_titles() {
        use agora_protocol::v1::TaskSnapshot;
        let s = Snapshot {
            tasks: vec![
                TaskSnapshot {
                    project_id: "p".into(),
                    task_id: "t1".into(),
                    title: "Local t1".into(),
                    local_board_node_id: "n1".into(),
                    ..Default::default()
                },
                TaskSnapshot {
                    project_id: "p".into(),
                    task_id: "t9".into(),
                    title: "Local t9".into(),
                    local_board_node_id: "n1".into(),
                    ..Default::default()
                },
                TaskSnapshot {
                    project_id: "p".into(),
                    task_id: "t1".into(),
                    title: "Ship\x1b[2J it".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let notice = |i: u64, personal: bool, task: &str| Notice {
            notice_id: format!("n{i}"),
            project_id: "p".into(),
            task_id: task.into(),
            channel: if personal {
                String::new()
            } else {
                "#build".into()
            },
            personal,
            accepted_ms: i,
            created_ms: i,
        };
        let mut notices: Vec<Notice> = (1..=7).map(|i| notice(i, false, "t9")).collect();
        notices.push(notice(20, true, "t1"));
        let tr = Traffic::of(&s, &[], &|_| String::new(), 0, &notices);
        assert_eq!(tr.notices.len(), NOTICE_ROWS + 1);
        assert_eq!(tr.notices[0].at_ms, 7, "newest first");
        assert_eq!(tr.notices[0].title, None, "a task the snapshot has not got");
        assert_eq!(tr.notices[0].channel, "#build");
        let mine = tr.notices.last().unwrap();
        assert!(mine.personal);
        assert_eq!(mine.title.as_deref(), Some("Ship[2J it"));
    }

    #[test]
    fn at_most_the_newest_fifty_are_kept() {
        let s = Snapshot {
            pos: 100,
            recent_messages: (1..=60)
                .map(|i| posted(i, "n1", "agent-1", "agent-2", &format!("m{i}")))
                .collect(),
            ..Default::default()
        };
        let m = messages(&s);
        assert_eq!(m.len(), MAX_MESSAGES);
        assert_eq!(m[0].body, "m11");
        assert_eq!(m[49].body, "m60");
    }

    #[test]
    fn the_map_is_the_hub_its_machines_by_name_and_their_agents_with_helpers_under_them() {
        let s = Snapshot {
            pos: 10,
            nodes: vec![node("zeta", false), node("alpha", true)],
            agents: vec![
                agent("alpha", "agent-1", ""),
                agent("alpha", "agent-2", "agent-1"),
                agent("alpha", "agent-3", "agent-2"),
                agent("alpha", "agent-4", ""),
                agent("zeta", "agent-1", ""),
                agent("gone", "agent-9", ""),
            ],
            recent_messages: vec![posted(1, "alpha", "agent-1", "agent-4", "hi")],
            ..Default::default()
        };
        let rows = vec![Row {
            id: "alpha/agent-1".into(),
            label: " shell · teal".into(),
            state: "Working".into(),
            needs_you: true,
            terminal: true,
            header: false,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        }];
        let tr = Traffic::of(&s, &rows, &|_| "offline".into(), 0, &[]);
        let lines: Vec<String> = tr
            .map
            .iter()
            .map(|l| format!("{}{}", l.lead, if l.id.is_empty() { "hub" } else { &l.id }))
            .collect();
        assert_eq!(
            lines,
            [
                "hub",
                "├─ alpha",
                "│  ├─ alpha/agent-1",
                "│  │  └─ alpha/agent-2",
                "│  │     └─ alpha/agent-3",
                "│  └─ alpha/agent-4",
                "├─ zeta",
                "│  └─ zeta/agent-1",
                "└─ gone/agent-9",
            ]
        );
        assert_eq!(
            tr.map[0].place,
            Place::Hub {
                machines: 2,
                agents: 6
            }
        );
        assert_eq!(
            tr.map[2].place,
            Place::Agent {
                needs_you: true,
                running: true,
                state: "Working".into(),
                traffic: 1
            }
        );
        assert_eq!(
            tr.map[6].place,
            Place::Machine {
                online: false,
                presence: "offline".into()
            }
        );
        assert_eq!(tr.name("alpha/agent-1"), "shell · teal");
        assert_eq!(tr.name("nobody/agent-7"), "nobody/agent-7");
    }
}
