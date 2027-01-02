//! M8.9: the team chat and the map in the terminal client, as text. Both are pure functions of the hub's snapshot (render is pure,
//! AGENTS.md): the messages are the snapshot's newest ones (ADR-0103), folded as the web window folds them (`apps/web/src/net/view.ts`
//! `postMessage`: a message between two machines is recorded by both and shown once; a sender another machine names is shown with the
//! machine that said so; `recentMessages`: the copies of one `#channel` post are one row to the channel), and the map is ADR-0129's picture as a tree: the hub, its machines by name, each machine's agents with their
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

/// ADR-0039: a post to a `#channel` in a shared project reaches every other running agent as a copy of its own, the channel's name
/// in front of the text (`[#name] text`), and each receiving machine records its own agents' copies. The copies within this span are
/// one post (t-979 F4, the web's `recentMessages` spans the same).
const CHANNEL_COPY_MS: u64 = 5_000;

/// A copy of a `#channel` post as the channel (`#name`) and the text after the prefix; `None` for any other message.
fn channel_copy(body: &str) -> Option<(&str, &str)> {
    let rest = body.strip_prefix("[#")?;
    let close = rest.find(']')?;
    let name = &rest[..close];
    if name.is_empty()
        || name.len() > 32
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    let text = rest[close + 1..].strip_prefix(' ')?;
    Some((&body[1..close + 2], text))
}

/// The row a channel post's copies folded into: the copy's body as it came, its channel and the agents it reached.
struct CopyHead {
    whole: String,
    reached: Vec<Reached>,
}

/// One agent a channel post's row counts: the machine that recorded its copy, whether that machine vouched for the sender, and
/// whether the copy's twin (the same copy as another machine recorded it) was already taken in.
struct Reached {
    to: String,
    producer: String,
    vouched: bool,
    paired: bool,
}

/// The snapshot's messages, oldest first, each once, at most [`MAX_MESSAGES`]; the copies of one `#channel` post are one row.
pub fn messages(s: &Snapshot) -> Vec<Message> {
    let mut entries: Vec<_> = s
        .recent_messages
        .iter()
        .filter(|p| p.pos <= s.pos)
        .collect();
    entries.sort_by_key(|p| p.pos);
    let mut folded = HashSet::new();
    let mut out: Vec<Message> = Vec::new();
    // The row each pushed message's channel copies fold into, in step with `out`.
    let mut heads: Vec<Option<CopyHead>> = Vec::new();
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
        if let Some(i) = out.iter().position(|x| {
            !x.paired
                && x.producer != m.producer
                && (vouched || x.via.is_none())
                && x.from == m.from
                && x.to == m.to
                && x.body == m.body
        }) {
            let twin = &mut out[i];
            twin.paired = true;
            if vouched {
                twin.via = None;
            }
            if let Some(h) = heads[i].as_mut() {
                for r in h.reached.iter_mut().filter(|r| r.to == m.to) {
                    r.paired = true;
                    r.vouched |= vouched;
                }
            }
            continue;
        }
        // t-979 F4: a copy of a `#channel` post folds into the row of an earlier copy of that post — one row "to #name" with the
        // text without the prefix. A copy only its receiving machine reports folds into the copies that machine reported, or into a
        // row the sender's machine vouches for, never into another machine's unconfirmed copy; a vouched copy confirms the row, as a
        // twin does.
        let copy = channel_copy(&m.body);
        if let Some((channel, text)) = copy {
            // A twin of a copy the row already counts is that copy, not one more agent reached (t-3963 review, agent-188): the web
            // drops twins before it folds (`postMessage`), but here the row may have folded already, so the twin check above no
            // longer sees it. The same vouching rule; a vouched twin confirms the row.
            let twin = (0..out.len()).rev().find_map(|i| {
                let h = heads[i].as_ref()?;
                if out[i].from != m.from
                    || h.whole != m.body
                    || out[i].at_ms.abs_diff(m.at_ms) > CHANNEL_COPY_MS
                {
                    return None;
                }
                let j = h.reached.iter().position(|r| {
                    r.to == m.to && r.producer != m.producer && !r.paired && (vouched || r.vouched)
                })?;
                Some((i, j))
            });
            if let Some((i, j)) = twin {
                if let Some(r) = heads[i].as_mut().and_then(|h| h.reached.get_mut(j)) {
                    r.paired = true;
                    r.vouched |= vouched;
                }
                if vouched {
                    out[i].via = None;
                }
                continue;
            }
            let head = (0..out.len()).rev().find(|&i| {
                heads[i].as_ref().is_some_and(|h| {
                    out[i].from == m.from
                        && h.whole == m.body
                        && !h.reached.iter().any(|r| r.to == m.to)
                        && out[i].at_ms.abs_diff(m.at_ms) <= CHANNEL_COPY_MS
                        && (m.via.is_none() || out[i].via.is_none() || out[i].via == m.via)
                })
            });
            if let Some(i) = head {
                let row = &mut out[i];
                row.to = channel.to_string();
                row.body = text.to_string();
                if m.via.is_none() {
                    row.via = None;
                }
                if let Some(h) = heads[i].as_mut() {
                    h.reached.push(Reached {
                        to: m.to.clone(),
                        producer: m.producer.clone(),
                        vouched,
                        paired: false,
                    });
                }
                continue;
            }
        }
        heads.push(copy.map(|_| CopyHead {
            whole: m.body.clone(),
            reached: vec![Reached {
                to: m.to.clone(),
                producer: m.producer.clone(),
                vouched,
                paired: false,
            }],
        }));
        out.push(m);
        if out.len() > MAX_MESSAGES {
            out.remove(0);
            heads.remove(0);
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
    /// ADR-0169 Amendment B: a flow's message to this person (`personal` too), in place of an accepted task.
    pub flow: Option<FlowSays>,
}

/// ADR-0169 Amendment B: a flow's name and its `message` step's text, from the owner's signed statement (untrusted: plain text only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowSays {
    pub name: String,
    pub text: String,
}

/// A notice as a team chat row: the board's task title (plain, one line; `None` when the snapshot has not got the task) and the
/// project's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeRow {
    pub channel: String,
    pub personal: bool,
    /// A flow's message to this person (one line each), not an accepted task.
    pub flow: Option<FlowSays>,
    pub title: Option<String>,
    pub project: String,
    pub at_ms: u64,
}

/// The most notice rows of each sort (channel, personal, a flow's message) the team chat shows, as the web window.
pub const NOTICE_ROWS: usize = 5;

fn notice_rows(s: &Snapshot, notices: &[Notice], personal: bool) -> Vec<NoticeRow> {
    let mut list: Vec<&Notice> = notices
        .iter()
        .filter(|n| n.personal == personal && n.flow.is_none())
        .collect();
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
            flow: None,
            title: task_title(s, n),
            project: crate::board::project_label(s, &n.project_id),
            at_ms: n.accepted_ms,
        })
        .collect()
}

/// The longest flow text a row keeps (the hub's bound is 1,024 bytes; the row cuts it to its width).
const FLOW_TEXT_MAX: usize = 1024;

/// ADR-0169 Amendment B: the newest flow messages to this person as rows, each its flow's name and text as one plain line.
fn flow_rows(s: &Snapshot, notices: &[Notice]) -> Vec<NoticeRow> {
    let mut list: Vec<(&Notice, &FlowSays)> = notices
        .iter()
        .filter_map(|n| n.flow.as_ref().map(|f| (n, f)))
        .collect();
    list.sort_by(|(a, _), (b, _)| {
        b.created_ms
            .cmp(&a.created_ms)
            .then_with(|| b.notice_id.cmp(&a.notice_id))
    });
    list.into_iter()
        .take(NOTICE_ROWS)
        .map(|(n, f)| NoticeRow {
            channel: String::new(),
            personal: true,
            flow: Some(FlowSays {
                name: crate::board::one_line(&f.name, 40),
                text: crate::board::one_line(&f.text, FLOW_TEXT_MAX),
            }),
            title: task_title(s, n),
            project: crate::board::project_label(s, &n.project_id),
            at_ms: n.created_ms,
        })
        .collect()
}

/// The board's title of a notice's task (plain, one line), when the snapshot has the task.
fn task_title(s: &Snapshot, n: &Notice) -> Option<String> {
    s.tasks
        .iter()
        .find(|t| {
            t.local_board_node_id.is_empty()
                && agora_core::same_project(&t.project_id, &n.project_id)
                && t.task_id == n.task_id
        })
        .map(|t| crate::board::one_line(&t.title, crate::board::TITLE_MAX))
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
        let host = |n: &NodeSnapshot| crate::split::machine_name(n).to_string();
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
        rows.extend(flow_rows(s, notices));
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

    /// ADR-0039 (t-979 F4, as the web's `recentMessages` folds them): a post to a `#channel` reaches each other running agent as a
    /// copy of its own (`[#name] text`), and each receiving machine records its own agents' copies. They are one row "to #name", its
    /// text without the prefix; a vouched copy confirms the row; a lone copy stays as it came.
    #[test]
    fn a_channel_posts_copies_are_one_row_to_the_channel_without_the_prefix() {
        let s = Snapshot {
            pos: 10,
            recent_messages: vec![
                // One post to #dev reached two agents on n2, and n2 recorded both copies.
                posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] hello"),
                posted(2, "n2", "n1/agent-1", "agent-3", "[#dev] hello"),
            ],
            ..Default::default()
        };
        let m = messages(&s);
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!(m[0].from, "n1/agent-1");
        assert_eq!(m[0].to, "#dev");
        assert_eq!(m[0].body, "hello");
        assert_eq!(m[0].via.as_deref(), Some("n2"), "reported by n2");
        assert!(!m[0].between_machines(), "a channel is no machine");

        // The sender's machine's own copy vouches for the post: one row, no "reported by", in either order.
        for order in [false, true] {
            let own = posted(1, "n1", "agent-1", "agent-2", "[#dev] hi");
            let other = posted(2, "n2", "n1/agent-1", "agent-3", "[#dev] hi");
            let s = Snapshot {
                pos: 10,
                recent_messages: if order {
                    vec![other, own]
                } else {
                    vec![own, other]
                },
                ..Default::default()
            };
            let m = messages(&s);
            assert_eq!(m.len(), 1, "{m:?}");
            assert_eq!((m[0].to.as_str(), m[0].body.as_str()), ("#dev", "hi"));
            assert_eq!(m[0].via, None, "{order}");
        }

        // A lone copy stays as it came: to its one agent, prefix and all.
        let lone = messages(&Snapshot {
            pos: 10,
            recent_messages: vec![posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] solo")],
            ..Default::default()
        });
        assert_eq!(lone.len(), 1);
        assert_eq!(
            (lone[0].to.as_str(), lone[0].body.as_str()),
            ("n2/agent-2", "[#dev] solo")
        );
        assert_eq!(lone[0].via.as_deref(), Some("n2"));
    }

    /// ADR-0039: two receiving machines' unconfirmed copies never fold with each other (no id ties them, ADR-0074); copies of
    /// another text, another channel or another sender are another post, and so are the copies of a post further apart than the span.
    #[test]
    fn channel_copies_fold_only_with_what_the_same_post_says() {
        let fold = |recent: Vec<_>| {
            messages(&Snapshot {
                pos: 100,
                recent_messages: recent,
                ..Default::default()
            })
        };
        // Two machines, neither vouched: two rows, each as it came.
        let two = fold(vec![
            posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
            posted(2, "n3", "n1/agent-1", "agent-3", "[#dev] hi"),
        ]);
        assert_eq!(two.len(), 2, "{two:?}");
        assert_eq!(two[0].to, "n2/agent-2");
        assert_eq!(two[1].to, "n3/agent-3");
        // Another text, another channel, another sender: three posts.
        assert_eq!(
            fold(vec![
                posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
                posted(2, "n2", "n1/agent-1", "agent-3", "[#dev] other"),
                posted(3, "n2", "n1/agent-1", "agent-4", "[#ops] hi"),
                posted(4, "n2", "n1/agent-5", "agent-6", "[#dev] hi"),
            ])
            .len(),
            4
        );
        // The same recipient twice is not one more agent reached.
        assert_eq!(
            fold(vec![
                posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
                posted(2, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
            ])
            .len(),
            2
        );
        // The span is 5 s: exactly that folds, a second more is another post.
        assert_eq!(
            fold(vec![
                posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
                posted(6, "n2", "n1/agent-1", "agent-3", "[#dev] hi"),
            ])
            .len(),
            1
        );
        assert_eq!(
            fold(vec![
                posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
                posted(7, "n2", "n1/agent-1", "agent-3", "[#dev] hi"),
            ])
            .len(),
            2
        );
        // Only a `#name` of the channel's own shape counts; anything else is a message as it came.
        for body in ["[#DEV] hi", "[#dev]hi", "[#] hi", "[#dev", "#dev hi"] {
            let m = fold(vec![
                posted(1, "n2", "n1/agent-1", "agent-2", body),
                posted(2, "n2", "n1/agent-1", "agent-3", body),
            ]);
            assert_eq!(m.len(), 2, "{body}: {m:?}");
            assert_eq!(m[0].body, body);
        }
        // A `#name` at the 32-character cap is a channel; one longer is not.
        let name = "a".repeat(32);
        let long = format!("a{}", "b".repeat(32));
        assert_eq!(
            fold(vec![
                posted(1, "n2", "n1/agent-1", "agent-2", &format!("[#{name}] hi")),
                posted(2, "n2", "n1/agent-1", "agent-3", &format!("[#{name}] hi")),
            ])
            .len(),
            1
        );
        assert_eq!(
            fold(vec![
                posted(1, "n2", "n1/agent-1", "agent-2", &format!("[#{long}] hi")),
                posted(2, "n2", "n1/agent-1", "agent-3", &format!("[#{long}] hi")),
            ])
            .len(),
            2
        );
    }

    /// The same copy as two machines recorded it (a twin) is that copy once, also after its row folded (t-3963 review): a message of
    /// a channel copy's shape to two agents of n2, recorded by n1 and by n2. The web drops twins before it folds.
    #[test]
    fn a_twin_of_a_folded_channel_copy_is_not_another_row() {
        let fold = |recent: Vec<_>| {
            messages(&Snapshot {
                pos: 100,
                recent_messages: recent,
                ..Default::default()
            })
        };
        // The sender's machine's copies first, then the receiver's twins: one row, vouched.
        let m = fold(vec![
            posted(1, "n1", "agent-1", "n2/agent-2", "[#dev] hi"),
            posted(2, "n1", "agent-1", "n2/agent-3", "[#dev] hi"),
            posted(3, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
            posted(4, "n2", "n1/agent-1", "agent-3", "[#dev] hi"),
        ]);
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!((m[0].to.as_str(), m[0].body.as_str()), ("#dev", "hi"));
        assert_eq!(m[0].via, None);
        // The receiver's copies first: they fold under n2's mark, and the sender's machine's twins confirm the row.
        let m = fold(vec![
            posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
            posted(2, "n2", "n1/agent-1", "agent-3", "[#dev] hi"),
            posted(3, "n1", "agent-1", "n2/agent-2", "[#dev] hi"),
            posted(4, "n1", "agent-1", "n2/agent-3", "[#dev] hi"),
        ]);
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!(m[0].via, None, "confirmed");
        // A third machine's unconfirmed copy is no twin of n2's unconfirmed one: two copies nobody confirmed never vouch for each other.
        let m = fold(vec![
            posted(1, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
            posted(2, "n2", "n1/agent-1", "agent-3", "[#dev] hi"),
            posted(3, "n3", "n1/agent-1", "n2/agent-2", "[#dev] hi"),
        ]);
        assert_eq!(m.len(), 2, "{m:?}");
        assert_eq!(m[0].via.as_deref(), Some("n2"));
        assert_eq!(m[1].via.as_deref(), Some("n3"));
        // A twin is taken in once: the same copy from a third machine again is another row.
        let m = fold(vec![
            posted(1, "n1", "agent-1", "n2/agent-2", "[#dev] hi"),
            posted(2, "n1", "agent-1", "n2/agent-3", "[#dev] hi"),
            posted(3, "n2", "n1/agent-1", "agent-2", "[#dev] hi"),
            posted(4, "n3", "n1/agent-1", "n2/agent-2", "[#dev] hi"),
        ]);
        assert_eq!(m.len(), 2, "{m:?}");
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
            flow: None,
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
        assert_eq!(mine.flow, None);
        // ADR-0169 Amendment B (t-6526): a flow's messages are a sort of their own, by when they were kept, as one plain line each.
        let said = |i: u64, text: &str| Notice {
            flow: Some(FlowSays {
                name: "tri\x1b[2Jage".into(),
                text: text.into(),
            }),
            ..notice(i, true, "t1")
        };
        notices.extend((30..=36).map(|i| said(i, "Look\n  at\x1b[2J it")));
        let tr = Traffic::of(&s, &[], &|_| String::new(), 0, &notices);
        assert_eq!(tr.notices.len(), 2 * NOTICE_ROWS + 1);
        let flows: Vec<&NoticeRow> = tr.notices.iter().filter(|n| n.flow.is_some()).collect();
        assert_eq!(flows.len(), NOTICE_ROWS);
        assert_eq!(flows[0].at_ms, 36, "newest first");
        assert!(flows[0].personal);
        assert_eq!(
            flows[0].flow,
            Some(FlowSays {
                name: "tri[2Jage".into(),
                text: "Look at[2J it".into(),
            })
        );
        assert_eq!(flows[0].title.as_deref(), Some("Ship[2J it"));
        assert_eq!(
            tr.notices
                .iter()
                .filter(|n| n.personal && n.flow.is_none())
                .count(),
            1,
            "a flow's message is no accepted task"
        );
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

    fn accepted(id: &str, accepted_ms: u64, created_ms: u64) -> Notice {
        Notice {
            notice_id: id.into(),
            project_id: "org/demo".into(),
            task_id: id.into(),
            channel: format!("#{id}"),
            personal: false,
            accepted_ms,
            created_ms,
            flow: None,
        }
    }

    #[test]
    fn acceptance_breaks_ties_by_creation_then_id_but_flows_use_creation() {
        let mut notices = vec![
            accepted("z", 9, 10),
            accepted("b", 9, 20),
            accepted("c", 9, 20),
            accepted("d", 8, 30),
        ];
        let flows = notices
            .iter()
            .map(|n| Notice {
                personal: true,
                channel: String::new(),
                flow: Some(FlowSays {
                    name: "build".into(),
                    text: n.notice_id.clone(),
                }),
                ..n.clone()
            })
            .collect::<Vec<_>>();
        notices.extend(flows);
        let tr = Traffic::of(&Snapshot::default(), &[], &|_| String::new(), 0, &notices);
        let order: Vec<_> = tr
            .notices
            .iter()
            .map(|n| {
                let label = n
                    .flow
                    .as_ref()
                    .map_or(n.channel.as_str(), |f| f.text.as_str());
                (label, n.at_ms)
            })
            .collect();
        assert_eq!(
            order,
            [
                ("#c", 9),
                ("#b", 9),
                ("#z", 9),
                ("#d", 8),
                ("d", 30),
                ("c", 20),
                ("b", 20),
                ("z", 10),
            ]
        );
    }

    #[test]
    fn each_notice_group_keeps_its_own_five_newest_rows() {
        let mut notices = Vec::new();
        for i in 1..=6 {
            let channel = accepted(&format!("n{i}"), i, i);
            let personal = Notice {
                personal: true,
                channel: String::new(),
                ..channel.clone()
            };
            let flow = Notice {
                flow: Some(FlowSays {
                    name: "test".into(),
                    text: i.to_string(),
                }),
                ..personal.clone()
            };
            notices.extend([flow, personal, channel]);
        }
        let tr = Traffic::of(&Snapshot::default(), &[], &|_| String::new(), 0, &notices);
        assert_eq!(tr.notices.len(), 15);
        for (index, group) in tr.notices.as_chunks::<5>().0.iter().enumerate() {
            assert_eq!(
                group.iter().map(|n| n.at_ms).collect::<Vec<_>>(),
                [6, 5, 4, 3, 2]
            );
            assert!(group
                .iter()
                .all(|n| n.personal == (index != 0) && n.flow.is_some() == (index == 2)));
        }
    }

    #[test]
    fn notices_match_both_task_and_project_and_limit_displayed_characters() {
        use agora_protocol::v1::TaskSnapshot;
        let task = |project: &str, id: &str, title: &str| TaskSnapshot {
            project_id: project.into(),
            task_id: id.into(),
            title: title.into(),
            ..Default::default()
        };
        let s = Snapshot {
            tasks: vec![
                task("other", "t1", "other project"),
                task("org/demo", "t2", "other task"),
                task("org/demo", "t1", &"界".repeat(121)),
            ],
            ..Default::default()
        };
        let channel = Notice {
            channel: format!("#{}", "a".repeat(40)),
            ..accepted("t1", 1, 2)
        };
        let flow = Notice {
            channel: String::new(),
            personal: true,
            flow: Some(FlowSays {
                name: "ü".repeat(41),
                text: "界".repeat(1025),
            }),
            ..channel.clone()
        };
        let tr = Traffic::of(&s, &[], &|_| String::new(), 0, &[channel, flow]);
        assert_eq!(tr.notices.len(), 2);
        for row in &tr.notices {
            assert_eq!(row.project, "demo");
            assert_eq!(
                row.title.as_ref().unwrap(),
                &format!("{}…", "界".repeat(119))
            );
        }
        assert_eq!(tr.notices[0].channel, format!("#{}…", "a".repeat(38)));
        let f = tr.notices[1].flow.as_ref().unwrap();
        assert_eq!(f.name, format!("{}…", "ü".repeat(39)));
        assert_eq!(f.text, format!("{}…", "界".repeat(1023)));
    }

    #[test]
    fn the_map_orders_equal_hosts_by_id_and_agents_by_number_then_local_name() {
        let named = |id, host: &str| NodeSnapshot {
            hostname: host.into(),
            ..node(id, true)
        };
        let s = Snapshot {
            nodes: vec![
                named("b", "same"),
                named("a", "same"),
                named("z", ""),
                named("y", "alpha"),
            ],
            agents: vec![
                agent("a", "agent-10", ""),
                agent("a", "other-2", ""),
                agent("a", "agent-2", ""),
                agent("a", "plain", ""),
            ],
            ..Default::default()
        };
        let tr = Traffic::of(&s, &[], &|_| "offline".into(), 0, &[]);
        let ids: Vec<_> = tr.map.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "",
                "y",
                "a",
                "a/agent-2",
                "a/other-2",
                "a/agent-10",
                "a/plain",
                "b",
                "z"
            ]
        );
        assert_eq!(tr.map[1].name, "alpha");
        assert_eq!(
            tr.map[1].place,
            Place::Machine {
                online: true,
                presence: String::new()
            }
        );
        let last = tr.map.last().unwrap();
        assert_eq!(last.name, "z");
        assert_eq!(last.lead, "└─ ");
    }

    #[test]
    fn headers_do_not_supply_agent_labels_and_traffic_counts_both_directions() {
        let mut stopped = agent("n", "agent-1", "");
        stopped.running = false;
        let s = Snapshot {
            pos: 3,
            nodes: vec![node("n", true)],
            agents: vec![
                stopped,
                agent("n", "agent-2", ""),
                agent("n", "agent-3", ""),
            ],
            recent_messages: vec![
                posted(1, "n", "agent-1", "agent-2", "one"),
                posted(2, "n", "agent-2", "agent-1", "two"),
                posted(3, "n", "agent-2", "agent-3", "three"),
            ],
            ..Default::default()
        };
        let row = |header, label: &str, state: &str| Row {
            id: "n/agent-1".into(),
            label: label.into(),
            state: state.into(),
            needs_you: header,
            terminal: false,
            header,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: false,
        };
        let rows = [
            row(true, "heading", ""),
            row(false, "  ↳  Worker  ", "Stopped"),
        ];
        let tr = Traffic::of(&s, &rows, &|_| String::new(), 0, &[]);
        assert_eq!(tr.name("n/agent-1"), "Worker");
        assert_eq!(tr.map[2].name, "Worker");
        assert_eq!(
            tr.map[2].place,
            Place::Agent {
                needs_you: false,
                running: false,
                state: "Stopped".into(),
                traffic: 2
            }
        );
        let counts: Vec<_> = tr
            .map
            .iter()
            .filter_map(|l| match &l.place {
                Place::Agent { traffic, .. } => Some(*traffic),
                _ => None,
            })
            .collect();
        assert_eq!(counts, [2, 3, 1]);
    }

    #[test]
    fn task_title_matches_across_project_id_case_and_git_suffix() {
        let s = Snapshot {
            tasks: vec![agora_protocol::v1::TaskSnapshot {
                project_id: "github.com/org/repo#1".into(),
                task_id: "t-1".into(),
                title: "Fix it".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let notice = |project_id: &str| Notice {
            notice_id: "n-1".into(),
            project_id: project_id.into(),
            task_id: "t-1".into(),
            channel: "#build".into(),
            personal: false,
            accepted_ms: 1,
            created_ms: 1,
            flow: None,
        };
        let literal = notice("github.com/org/repo#1");
        let folded = notice("github.com/Org/Repo.git#1");
        assert_eq!(task_title(&s, &literal).as_deref(), Some("Fix it"));
        assert_eq!(task_title(&s, &folded).as_deref(), Some("Fix it"));
    }

    #[test]
    fn traffic_map_shows_renamed_machine_display_name() {
        let s = Snapshot {
            nodes: vec![NodeSnapshot {
                node_id: "n1".into(),
                hostname: "ubuntu-01".into(),
                display_name: "Build box".into(),
                online: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let tr = Traffic::of(&s, &[], &|_| String::new(), 0, &[]);
        assert_eq!(tr.map[1].name, "Build box");
    }
}
