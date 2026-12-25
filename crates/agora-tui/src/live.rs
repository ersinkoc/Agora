//! t-13411: the hub's events applied to the snapshot a console holds, so a change on a machine does not cost a new connection and a
//! whole snapshot. Only the kinds that come often are known here; each does what the hub's projection does with it, for the fields the
//! terminal client reads. Every other kind, and a known one that does not fit the snapshot, asks for a fresh snapshot ([`Live::Fresh`]):
//! an event this file does not know never leaves the list silently old.

use agora_protocol::v1::{event::Body, Event, PositionedEvent, Snapshot};
use prost::Message;

/// What an event did to the snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    /// Something a view may show changed.
    Changed,
    /// Nothing the terminal client shows changed.
    Same,
    /// The snapshot cannot take it: only a fresh one says what is true now.
    Fresh,
}

/// ADR-0103: the hub's own bounds for a window's messages (`WINDOW_MESSAGES`, `WINDOW_BYTES`).
const MAX_MESSAGES: usize = 50;
const MAX_MESSAGE_BYTES: usize = 256 * 1024;

/// The kinds that change nothing the terminal client reads from a snapshot, by name: the hub's view keeps nothing of them, or a field no
/// view here shows, or `client::Seen` keeps them itself. A kind is added only with that reason; a new kind of the schema is not in it.
fn shows_nothing(body: &Body) -> bool {
    matches!(
        body,
        // Fields of an agent, a machine or a folder that no view here reads.
        Body::AgentReachChanged(_)
            | Body::AgentUnreadChanged(_)
            | Body::AgentResources(_)
            | Body::JobChanged(_)
            | Body::JobResources(_)
            | Body::WorkspaceHeldChanged(_)
            // Kept by `client::Seen`, beside the snapshot.
            | Body::AgentSessionConfig(_)
            | Body::AgentCommands(_)
            | Body::AgentQuotaObserved(_)
            | Body::FilesChanged(_)
            | Body::ProjectNoticesChanged(_)
            | Body::PersonalNoticesChanged(_)
            | Body::PreviewSuggested(_)
            | Body::OpenUrlOffered(_)
            // The hub's view keeps nothing of them.
            | Body::PreviewSuggestionGone(_)
            | Body::PreviewChanged(_)
            | Body::BrowserSeen(_)
            | Body::BrowserGone(_)
    )
}

/// Whether `e` can be applied to a snapshot at all; one that cannot needs a fresh one, whatever the snapshot holds.
pub fn known(e: &Event) -> bool {
    e.body.as_ref().is_some_and(|body| {
        shows_nothing(body)
            || matches!(
                body,
                Body::AgentStateChanged(_)
                    | Body::AgentSessionReported(_)
                    | Body::AgentUsageReported(_)
                    | Body::NodeResources(_)
                    | Body::WorkspaceStatusChanged(_)
                    | Body::GitStatusChanged(_)
                    | Body::TerminalTitleChanged(_)
                    | Body::MessagePosted(_)
            )
    })
}

/// Applies one event to `s`. An event at or before the snapshot's position is in it already.
pub fn apply(s: &mut Snapshot, p: &PositionedEvent) -> Live {
    if p.pos <= s.pos {
        return Live::Same;
    }
    let Some((ev, body)) = p.event.as_ref().and_then(|e| Some((e, e.body.as_ref()?))) else {
        return Live::Fresh;
    };
    let did = body_applied(s, p, ev, body);
    if did != Live::Fresh {
        s.pos = p.pos;
        // Any event from a machine says it was there then.
        if let Some(n) = s.nodes.iter_mut().find(|n| n.node_id == ev.producer_id) {
            n.last_event_ms = n.last_event_ms.max(ev.at_ms);
        }
    }
    did
}

fn body_applied(s: &mut Snapshot, p: &PositionedEvent, ev: &Event, body: &Body) -> Live {
    if shows_nothing(body) {
        return Live::Same;
    }
    let producer = ev.producer_id.as_str();
    let q = |id: &str| format!("{producer}/{id}");
    let did = match body {
        // `state_since_ms` stays as it was: the hub's rule for it needs what the hub alone remembers of a resumed run, and no view here
        // reads it. A view that will must ask for a fresh list, or have the rule here first.
        Body::AgentStateChanged(e) => agent(s, &q(&e.agent_id))
            .map(|a| set(&mut a.state, e.state) | set(&mut a.reported, e.reported)),
        Body::AgentSessionReported(e) => {
            agent(s, &q(&e.agent_id)).map(|a| set(&mut a.session_id, Some(e.session_id.clone())))
        }
        Body::AgentUsageReported(e) => agent(s, &q(&e.agent_id)).map(|a| {
            a.input_tokens = a.input_tokens.saturating_add(e.input_tokens);
            a.output_tokens = a.output_tokens.saturating_add(e.output_tokens);
            // Only a report that counted tokens names the model (ADR-0123 Amendment A), and the one an adapter says it runs on goes
            // before it (the hub's `agent_model`).
            if a.current_model.is_empty()
                && !e.model.is_empty()
                && (e.input_tokens > 0 || e.output_tokens > 0)
            {
                a.model.clone_from(&e.model);
            }
            if e.context_tokens > 0 || e.context_window > 0 {
                a.context_tokens = e.context_tokens;
                a.context_window = e.context_window;
            }
            if let Some(cost) = e.cost_micros.filter(|_| !e.currency.is_empty()) {
                if set(&mut a.currency, e.currency.clone()) {
                    a.cost_micros = None;
                }
                a.cost_micros = Some(a.cost_micros.unwrap_or(0).saturating_add(cost));
            }
            true
        }),
        // A machine's numbers are its own: the producer decides, never the id in the body.
        Body::NodeResources(e) => s.nodes.iter_mut().find(|n| n.node_id == producer).map(|n| {
            let mut changed = set(&mut n.agents_running, e.agents_running)
                | set(&mut n.terminals_open, e.terminals_open)
                | set(&mut n.memory_used_bytes, e.memory_used_bytes);
            // ADR-0136: a report without them leaves the machine's last figures as they were.
            if e.cpu_count > 0 || e.memory_total_bytes > 0 || !e.disks.is_empty() {
                changed |= set(&mut n.memory_total_bytes, e.memory_total_bytes);
                n.memory_available_bytes = e.memory_available_bytes.min(e.memory_total_bytes);
                n.cpu_count = e.cpu_count;
                n.cpu_busy_permille = e.cpu_busy_permille.min(1000);
                n.disks = e.disks.iter().take(MAX_DISKS).cloned().collect();
                n.workspaces_bytes = e.workspaces_bytes;
                n.resources_at_ms = ev.at_ms;
            }
            changed
        }),
        Body::WorkspaceStatusChanged(e) => {
            let id = q(&e.workspace_id);
            s.workspaces
                .iter_mut()
                .find(|w| w.workspace_id == id)
                .map(|w| set(&mut w.files_changed, e.files_changed))
        }
        Body::GitStatusChanged(e) => {
            let id = q(&e.worktree_id);
            s.worktrees
                .iter_mut()
                .find(|w| w.worktree_id == id)
                .map(|w| {
                    set(&mut w.files_changed, e.files_changed)
                        | set(&mut w.insertions, e.insertions)
                        | set(&mut w.deletions, e.deletions)
                        | set(&mut w.head_commit, e.head_commit.clone())
                })
        }
        Body::TerminalTitleChanged(e) => {
            let id = q(&e.terminal_id);
            s.terminals
                .iter_mut()
                .find(|t| t.terminal_id == id)
                .map(|t| set(&mut t.title, e.title.clone()))
        }
        // The hub hides the messages of a forgotten agent or machine; one from a sender this snapshot does not hold is not judged here.
        // A copy recorded by the receiver's machine names its sender with the machine.
        Body::MessagePosted(e) => {
            let from = if e.from_agent_id.contains('/') {
                e.from_agent_id.clone()
            } else {
                q(&e.from_agent_id)
            };
            let held = s.nodes.iter().any(|n| n.node_id == producer) && agent(s, &from).is_some();
            held.then(|| {
                s.recent_messages.push(p.clone());
                keep_newest(&mut s.recent_messages);
                true
            })
        }
        _ => None,
    };
    match did {
        Some(true) => Live::Changed,
        Some(false) => Live::Same,
        None => Live::Fresh,
    }
}

/// The hub's bound of a machine's disks (`MAX_DISKS`).
const MAX_DISKS: usize = 8;

fn agent<'a>(s: &'a mut Snapshot, id: &str) -> Option<&'a mut agora_protocol::v1::AgentSnapshot> {
    s.agents.iter_mut().find(|a| a.agent_id == id)
}

/// Writes `new`; whether it was another value.
fn set<T: PartialEq>(at: &mut T, new: T) -> bool {
    let changed = *at != new;
    *at = new;
    changed
}

fn keep_newest(messages: &mut Vec<PositionedEvent>) {
    let (mut kept, mut bytes) = (0, 0);
    for m in messages.iter().rev() {
        bytes += m.encoded_len();
        if kept == MAX_MESSAGES || (bytes > MAX_MESSAGE_BYTES && kept > 0) {
            break;
        }
        kept += 1;
    }
    messages.drain(..messages.len() - kept);
}

#[cfg(test)]
mod tests {
    use super::*;
    use agora_protocol::v1::*;

    fn at(pos: u64, producer: &str, body: Body) -> PositionedEvent {
        PositionedEvent {
            pos,
            event: Some(Event {
                producer_id: producer.into(),
                at_ms: 1000 + pos,
                body: Some(body),
                ..Default::default()
            }),
        }
    }

    fn state(agent: &str) -> Body {
        Body::AgentStateChanged(AgentStateChanged {
            agent_id: agent.into(),
            state: AgentState::Working as i32,
            reported: true,
        })
    }

    fn list() -> Snapshot {
        Snapshot {
            pos: 10,
            nodes: vec![NodeSnapshot {
                node_id: "n1".into(),
                ..Default::default()
            }],
            agents: vec![AgentSnapshot {
                agent_id: "n1/agent-1".into(),
                running: true,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn what_does_not_fit_asks_for_a_fresh_snapshot_and_changes_nothing() {
        for p in [
            // An agent, a machine, a folder the snapshot does not hold.
            at(11, "n1", state("agent-2")),
            at(11, "n2", state("agent-1")),
            at(11, "n2", Body::NodeResources(NodeResources::default())),
            at(
                11,
                "n1",
                Body::WorkspaceStatusChanged(WorkspaceStatusChanged::default()),
            ),
            // A kind this file does not know, and an event without a body (one of a newer schema).
            at(11, "n1", Body::AgentStarted(AgentStarted::default())),
            PositionedEvent {
                pos: 11,
                event: Some(Event::default()),
            },
        ] {
            let mut s = list();
            assert_eq!(apply(&mut s, &p), Live::Fresh, "{p:?}");
            assert_eq!(s, list(), "{p:?}");
        }
    }

    #[test]
    fn an_event_the_snapshot_holds_already_is_not_applied_twice() {
        let usage = |pos| {
            at(
                pos,
                "n1",
                Body::AgentUsageReported(AgentUsageReported {
                    agent_id: "agent-1".into(),
                    input_tokens: 5,
                    ..Default::default()
                }),
            )
        };
        let mut s = list();
        assert_eq!(apply(&mut s, &usage(10)), Live::Same);
        assert_eq!(apply(&mut s, &usage(11)), Live::Changed);
        assert_eq!(apply(&mut s, &usage(11)), Live::Same);
        assert_eq!((s.agents[0].input_tokens, s.pos), (5, 11));
    }

    /// t-12005: a running job's figures come every few seconds and no view here reads them, so they never ask for a whole snapshot.
    #[test]
    fn a_running_jobs_figures_ask_for_no_fresh_snapshot() {
        let used = at(
            11,
            "n1",
            Body::JobResources(JobResources {
                job_id: vec![1; 16],
                agent_id: "agent-1".into(),
                cpu_permille: 250,
                ..Default::default()
            }),
        );
        let mut s = list();
        assert_eq!(apply(&mut s, &used), Live::Same);
        assert_eq!((s.pos, s.agents), (11, list().agents));
    }

    /// A kind is skipped only when it is named: one the schema adds, or one nobody thought about, asks for a fresh snapshot.
    #[test]
    fn a_kind_nobody_named_is_not_known() {
        for body in [
            Body::AgentStarted(AgentStarted::default()),
            Body::AgentExited(AgentExited::default()),
            Body::NodeOnline(NodeOnline::default()),
            Body::NodeOffline(NodeOffline::default()),
            Body::ApprovalRequested(ApprovalRequested::default()),
            Body::ApprovalResolved(ApprovalResolved::default()),
            Body::TaskChanged(TaskChanged::default()),
            Body::TerminalOpened(TerminalOpened::default()),
            Body::AgentInstallFinished(AgentInstallFinished::default()),
        ] {
            let e = Event {
                body: Some(body),
                ..Default::default()
            };
            assert!(!known(&e), "{e:?}");
        }
        assert!(!known(&Event::default()));
    }

    #[test]
    fn the_newest_messages_stay_within_the_hubs_bounds() {
        let post = |pos, body: &str| {
            at(
                pos,
                "n1",
                Body::MessagePosted(MessagePosted {
                    from_agent_id: "agent-1".into(),
                    to: "agent-1".into(),
                    body: body.into(),
                    ..Default::default()
                }),
            )
        };
        let mut s = list();
        for pos in 11..=70 {
            assert_eq!(apply(&mut s, &post(pos, "hi")), Live::Changed);
        }
        let kept: Vec<u64> = s.recent_messages.iter().map(|m| m.pos).collect();
        assert_eq!(kept, (21..=70).collect::<Vec<_>>());
        apply(&mut s, &post(71, &"y".repeat(200 * 1024)));
        apply(&mut s, &post(72, &"y".repeat(200 * 1024)));
        assert_eq!(s.recent_messages.len(), 1);
    }
}
