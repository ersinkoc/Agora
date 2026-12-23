//! ADR-0161 (the hub step): the agents' activity lines in the hub's projection ([`crate::activity`] has the rules).

use std::sync::atomic::Ordering;

use agora_protocol::v1::AgentActivity;

use super::{Hub, Inner};

/// [`Hub::take_activity`] with the hub's lock held.
fn keep(
    mut g: std::sync::MutexGuard<'_, Inner>,
    node: &str,
    link: u64,
    lines: Vec<AgentActivity>,
) -> Vec<AgentActivity> {
    let mut unkept = Vec::new();
    let view = &mut g.view;
    for mut line in lines {
        let key = crate::projection::qualified(node, &line.agent_id);
        let Some(a) = view
            .agents
            .get_mut(&key)
            .filter(|a| a.running && a.node_id == node)
        else {
            if !crate::activity::is_clear(&line) {
                unkept.push(line);
            }
            continue;
        };
        if crate::activity::is_clear(&line) {
            a.drop_activity(&mut view.activity_version);
            continue;
        }
        line.agent_id = key;
        match a.activity.as_mut() {
            Some((kept, by)) if *kept == line => *by = link,
            _ => {
                view.activity_version += 1;
                a.activity = Some((line, link));
                a.activity_version = view.activity_version;
            }
        }
    }
    ring(&g);
    unkept
}

impl Hub {
    /// ADR-0161: the version of the agents' activity lines, read without the hub's lock (each window's loop looks at it).
    pub(crate) fn activity_bell(&self) -> u64 {
        self.activity_bell.load(Ordering::Acquire)
    }

    /// [`Self::take_activity`] if the hub's lock is free now; `Err` gives the lines back untouched if it is held. Behind a slow disk it is
    /// held for as long as an event is being written, and a link must go on answering pings (t-13529).
    pub(crate) fn try_take_activity(
        &self,
        node: &str,
        link: u64,
        lines: Vec<AgentActivity>,
    ) -> Result<Vec<AgentActivity>, Vec<AgentActivity>> {
        if lines.is_empty() {
            return Ok(lines);
        }
        match self.inner.try_lock() {
            Ok(g) => Ok(keep(g, node, link, lines)),
            Err(std::sync::TryLockError::Poisoned(e)) => {
                Ok(keep(e.into_inner(), node, link, lines))
            }
            Err(std::sync::TryLockError::WouldBlock) => Err(lines),
        }
    }

    /// Whether the hub's lock is free now.
    #[cfg(test)]
    pub(crate) fn lock_free(&self) -> bool {
        !matches!(
            self.inner.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        )
    }

    /// ADR-0161: the lines one link of `node` let through ([`crate::activity::LinkLines`]), each [`crate::activity::bounded`] with
    /// `node_id` set. `link` is the hub's generation of that connection. A line is kept only for a running agent of `node` the hub
    /// knows, under the agent's hub-wide id (`<node>/<agent>`, as `AgentSnapshot.agent_id`); a clear drops the agent's line. A line
    /// equal to the one kept changes nothing the windows see. Gives back the lines it could not keep yet (no clear among them): the
    /// link tries them again ([`crate::activity::LinkLines::retry`]).
    pub fn take_activity(
        &self,
        node: &str,
        link: u64,
        lines: Vec<AgentActivity>,
    ) -> Vec<AgentActivity> {
        if lines.is_empty() {
            return lines;
        }
        keep(self.lock(), node, link, lines)
    }

    /// ADR-0161: the link `link` of `node` ended: the lines it set are dropped. A newer link of the node keeps the lines it set
    /// (the router lets an older link go only after the newer one is up).
    pub fn activity_link_closed(&self, node: &str, link: u64) {
        let mut g = self.lock();
        let view = &mut g.view;
        let mut version = view.activity_version;
        for a in view
            .agents
            .values_mut()
            .filter(|a| a.node_id == node && a.activity.as_ref().is_some_and(|(_, by)| *by == link))
        {
            a.drop_activity(&mut version);
        }
        view.activity_version = version;
        ring(&g);
    }

    /// ADR-0161: each line that changed after version `seen` (the agent's line, or its clear: the agent named, nothing else), as a
    /// window gets it (the agent's hub-wide id, `node_id` set), for the agents `keep` lets through by their hub-wide key (decided
    /// before the line is copied); the version read up to; and the oldest version among the lines `keep` deferred
    /// ([`crate::activity::Sees::NotMetYet`]). A forgotten agent is never listed.
    pub(crate) fn activity_after(
        &self,
        seen: u64,
        keep: impl Fn(&str) -> crate::activity::Sees,
    ) -> (Vec<AgentActivity>, u64, Option<u64>) {
        let g = self.lock();
        let mut out = Vec::new();
        let mut deferred: Option<u64> = None;
        for (key, a) in &g.view.agents {
            if a.activity_version <= seen || a.forgotten {
                continue;
            }
            match keep(key) {
                crate::activity::Sees::Yes => out.push(match &a.activity {
                    Some((line, _)) => line.clone(),
                    None => AgentActivity {
                        agent_id: key.clone(),
                        node_id: a.node_id.clone(),
                        ..Default::default()
                    },
                }),
                crate::activity::Sees::No => {}
                crate::activity::Sees::NotMetYet => {
                    deferred =
                        Some(deferred.map_or(a.activity_version, |d| d.min(a.activity_version)));
                }
            }
        }
        (out, g.view.activity_version, deferred)
    }
}

/// Tells the windows' loops that the lines changed: the bell takes the projection's version (a store only when it moved).
pub(super) fn ring(g: &Inner) {
    if g.activity_bell.load(Ordering::Relaxed) != g.view.activity_version {
        g.activity_bell
            .store(g.view.activity_version, Ordering::Release);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use agora_protocol::handshake::Support;
    use agora_protocol::v1::event::Body;
    use agora_protocol::v1::{
        AgentExited, AgentStarted, Event, Hello, NodeOnline, Resume, Role, ToolKind,
    };
    use prost::Message;

    use super::*;
    use crate::activity::{LinkLines, Sees, MAX_DEFERRED_LOOKS, MAX_RETRIES, RATE_MS};
    use crate::session::NodeSession;
    use crate::store::SqliteStore;

    fn support() -> Support {
        Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        }
    }

    fn event(node: &str, seq: u64, body: Body) -> Vec<u8> {
        Event {
            producer_id: node.into(),
            seq,
            at_ms: seq,
            body: Some(body),
        }
        .encode_to_vec()
    }

    fn online(node: &str) -> Body {
        Body::NodeOnline(NodeOnline {
            node_id: node.into(),
            hostname: "h".into(),
            os: "linux".into(),
            build: "b".into(),
            ..Default::default()
        })
    }

    fn started(node: &str, agent: &str, project: &str) -> Body {
        Body::AgentStarted(AgentStarted {
            agent_id: agent.into(),
            project_id: project.into(),
            node_id: node.into(),
            worktree_id: "w".into(),
            kind: "claude-acp".into(),
            level: 2,
            ..Default::default()
        })
    }

    /// A hub with `node` online and running `agents` (each `(agent, project)`), and the session's next seq.
    fn hub_with(node: &str, agents: &[(&str, &str)]) -> (Hub, Support) {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let sup = support();
        {
            let mut s = NodeSession::new(hub.store(), node, &sup);
            s.hello(
                &Hello {
                    role: Role::Node as i32,
                    protocol_generations: vec![1],
                    build: "t".into(),
                    ..Default::default()
                },
                0,
            )
            .unwrap();
            s.resume(&Resume::default()).unwrap();
            hub.ingest(&mut s, &event(node, 1, online(node))).unwrap();
            for (i, (agent, project)) in agents.iter().enumerate() {
                hub.ingest(
                    &mut s,
                    &event(node, 2 + i as u64, started(node, agent, project)),
                )
                .unwrap();
            }
        }
        (hub, sup)
    }

    /// A hub with `node` online, `running` agents running and `ended` agents that ran and exited (all in project `p`).
    fn hub_with_ended(node: &str, running: &[String], ended: &[String]) -> Hub {
        let mut agents: Vec<(&str, &str)> = running.iter().map(|n| (n.as_str(), "p")).collect();
        agents.extend(ended.iter().map(|n| (n.as_str(), "p")));
        let (hub, sup) = hub_with(node, &agents);
        let mut s = NodeSession::new(hub.store(), node, &sup);
        s.hello(
            &Hello {
                role: Role::Node as i32,
                protocol_generations: vec![1],
                build: "t".into(),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        s.resume(&Resume::default()).unwrap();
        let first = 2 + agents.len() as u64;
        for (i, agent) in ended.iter().enumerate() {
            let exited = Body::AgentExited(AgentExited {
                agent_id: agent.clone(),
                exit_code: 0,
                ..Default::default()
            });
            hub.ingest(&mut s, &event(node, first + i as u64, exited))
                .unwrap();
        }
        hub
    }

    /// `body` as the node's event `seq`, through a session of its own (as after a reconnect).
    fn more(hub: &Hub, sup: &Support, node: &str, seq: u64, body: Body) {
        let mut s = NodeSession::new(hub.store(), node, sup);
        s.hello(
            &Hello {
                role: Role::Node as i32,
                protocol_generations: vec![1],
                build: "t".into(),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        s.resume(&Resume::default()).unwrap();
        hub.ingest(&mut s, &event(node, seq, body)).unwrap();
    }

    fn started_run(node: &str, agent: &str, run: u8) -> Body {
        let Body::AgentStarted(mut e) = started(node, agent, "p") else {
            unreachable!()
        };
        e.run_id = vec![run; 16];
        Body::AgentStarted(e)
    }

    fn line(agent: &str, path: &str) -> AgentActivity {
        crate::activity::bounded(
            AgentActivity {
                agent_id: agent.into(),
                tool_kind: ToolKind::Edit as i32,
                path: path.into(),
                since_ms: 10,
                ..Default::default()
            },
            "n1",
            1_000,
        )
        .unwrap()
    }

    fn clear(agent: &str) -> AgentActivity {
        crate::activity::bounded(
            AgentActivity {
                agent_id: agent.into(),
                ..Default::default()
            },
            "n1",
            1_000,
        )
        .unwrap()
    }

    fn all(hub: &Hub, seen: u64) -> (Vec<AgentActivity>, u64) {
        let (lines, version, deferred) = hub.activity_after(seen, |_| Sees::Yes);
        assert_eq!(deferred, None);
        (lines, version)
    }

    /// t-13529: held, it gives every line back as it was and does not wait; free, it is [`Hub::take_activity`].
    #[test]
    fn lines_tried_while_the_lock_is_held_come_back_at_once() {
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let sent = vec![line("ghost", "1"), clear("ghost")];
        let held = hub.inner.lock().unwrap();
        assert_eq!(
            hub.try_take_activity("n1", 7, sent.clone()),
            Err(sent.clone())
        );
        drop(held);
        // An agent the hub does not know yet: its line is to be tried again, its clear is done.
        assert_eq!(
            hub.try_take_activity("n1", 7, sent),
            Ok(vec![line("ghost", "1")])
        );
    }

    #[test]
    fn a_running_agents_line_is_kept_under_its_hub_wide_id_and_an_unknown_agents_is_dropped() {
        let (hub, _) = hub_with("n1", &[("a", "p")]);
        assert_eq!(hub.activity_bell(), 0);
        hub.take_activity("n1", 7, vec![line("a", "src/lib.rs"), line("nobody", "x")]);
        let (lines, version) = all(&hub, 0);
        assert_eq!(
            lines.len(),
            1,
            "a frame for an agent the hub does not know is dropped"
        );
        assert_eq!(lines[0].agent_id, "n1/a");
        assert_eq!(lines[0].node_id, "n1");
        assert_eq!(lines[0].path, "src/lib.rs");
        assert_eq!(hub.activity_bell(), version);
        // The same line again (a resend at a welcome) changes nothing the windows see.
        hub.take_activity("n1", 7, vec![line("a", "src/lib.rs")]);
        assert_eq!(hub.activity_bell(), version);
        assert!(all(&hub, version).0.is_empty());
        // Another node cannot set this node's agent's line: the link decides the node.
        hub.take_activity("n2", 9, vec![line("a", "other")]);
        assert_eq!(hub.activity_bell(), version);
        // The snapshot's view holds it beside the agent's state.
        let (view, _) = hub.view();
        assert_eq!(
            view.agents["n1/a"]
                .activity
                .as_ref()
                .map(|(l, _)| l.path.as_str()),
            Some("src/lib.rs")
        );
    }

    #[test]
    fn a_plans_count_alone_is_kept_and_each_changed_count_reaches_the_windows() {
        let counted = |plan_done, plan_total| {
            crate::activity::bounded(
                AgentActivity {
                    agent_id: "a".into(),
                    plan_done,
                    plan_total,
                    ..Default::default()
                },
                "n1",
                1_000,
            )
            .unwrap()
        };
        let (hub, _) = hub_with("n1", &[("a", "p")]);
        hub.take_activity("n1", 7, vec![counted(1, 5)]);
        let (lines, v1) = all(&hub, 0);
        assert_eq!((lines[0].plan_done, lines[0].plan_total), (1, 5));
        hub.take_activity("n1", 7, vec![counted(2, 5)]);
        let (lines, v2) = all(&hub, v1);
        assert_eq!((lines[0].plan_done, lines[0].plan_total), (2, 5));
        // The snapshot's view holds the counts too.
        let (view, _) = hub.view();
        let kept = &view.agents["n1/a"].activity.as_ref().unwrap().0;
        assert_eq!((kept.plan_done, kept.plan_total), (2, 5));
        // The plan is gone: the clear drops the line.
        hub.take_activity("n1", 7, vec![counted(0, 0)]);
        let (lines, _) = all(&hub, v2);
        assert!(crate::activity::is_clear(&lines[0]));
        assert!(hub.view().0.agents["n1/a"].activity.is_none());
    }

    #[test]
    fn a_clear_an_exit_and_a_new_start_drop_the_line_and_the_windows_are_told() {
        let (hub, sup) = hub_with("n1", &[("a", "p"), ("b", "p")]);
        hub.take_activity("n1", 7, vec![line("a", "1"), line("b", "1")]);
        let (_, v1) = all(&hub, 0);
        // The node's clear.
        hub.take_activity("n1", 7, vec![clear("a")]);
        let (lines, v2) = all(&hub, v1);
        assert_eq!(
            lines,
            vec![AgentActivity {
                agent_id: "n1/a".into(),
                node_id: "n1".into(),
                ..Default::default()
            }]
        );
        // A clear for an agent with no line changes nothing.
        hub.take_activity("n1", 7, vec![clear("a")]);
        assert_eq!(hub.activity_bell(), v2);
        // The agent's end, through the event stream.
        let mut s = NodeSession::new(hub.store(), "n1", &sup);
        s.hello(
            &Hello {
                role: Role::Node as i32,
                protocol_generations: vec![1],
                build: "t".into(),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        s.resume(&Resume::default()).unwrap();
        hub.ingest(
            &mut s,
            &event(
                "n1",
                4,
                Body::AgentExited(AgentExited {
                    agent_id: "b".into(),
                    exit_code: 0,
                    ..Default::default()
                }),
            ),
        )
        .unwrap();
        let (lines, v3) = all(&hub, v2);
        assert_eq!(lines.len(), 1);
        assert_eq!(
            (
                lines[0].agent_id.as_str(),
                crate::activity::is_clear(&lines[0])
            ),
            ("n1/b", true)
        );
        assert_eq!(
            hub.activity_bell(),
            v3,
            "the event's path rings the bell too"
        );
        // A line for an agent that is not running is not kept.
        hub.take_activity("n1", 7, vec![line("b", "2")]);
        assert_eq!(hub.activity_bell(), v3);
    }

    #[test]
    fn a_newer_link_keeps_its_lines_when_the_older_link_ends() {
        let (hub, _) = hub_with("n1", &[("a", "p"), ("b", "p")]);
        hub.take_activity("n1", 1, vec![line("a", "1"), line("b", "1")]);
        // The node dialed again: the new link resends a's line; b's is still the old link's.
        hub.take_activity("n1", 2, vec![line("a", "1")]);
        let (_, before) = all(&hub, 0);
        hub.activity_link_closed("n1", 1);
        let (lines, after) = all(&hub, before);
        assert_eq!(lines.len(), 1, "only the old link's line goes");
        assert_eq!(lines[0].agent_id, "n1/b");
        assert!(crate::activity::is_clear(&lines[0]));
        let (view, _) = hub.view();
        assert!(view.agents["n1/a"].activity.is_some());
        hub.activity_link_closed("n1", 2);
        let (lines, _) = all(&hub, after);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].agent_id, "n1/a");
    }

    #[test]
    fn a_window_is_sent_only_the_lines_of_the_agents_whose_state_it_is_sent() {
        let (hub, _) = hub_with("n1", &[("a", "p"), ("b", "q")]);
        hub.take_activity("n1", 7, vec![line("a", "1"), line("b", "1")]);
        let (view, _) = hub.view();
        let scope = crate::scope::Scope::from_view(BTreeSet::from(["n1/p".to_string()]), &view);
        let (lines, _, _) = hub.activity_after(0, |key| scope.sees_agent(key));
        assert_eq!(
            lines
                .iter()
                .map(|l| l.agent_id.as_str())
                .collect::<Vec<_>>(),
            vec!["n1/a"]
        );
        // The snapshot a scoped window gets is cut the same way: field 63 only for the agents it holds.
        let cut = scope.filter_view(&view);
        assert!(cut.agents.contains_key("n1/a") && !cut.agents.contains_key("n1/b"));
        assert_eq!(scope.sees_agent("n1/b"), Sees::No);
        // A scope that has not met the agent yet sees nothing of it yet (read only: it learns nothing).
        let empty = crate::scope::Scope::from_view(
            BTreeSet::from(["n1/p".to_string()]),
            &crate::projection::View::default(),
        );
        assert_eq!(empty.sees_agent("n1/a"), Sees::NotMetYet);
    }

    #[tokio::test]
    async fn a_window_with_no_snapshot_is_sent_every_line_and_clear_and_nothing_while_nothing_changed(
    ) {
        let (hub, _) = hub_with("n1", &[("a", "p"), ("b", "p")]);
        hub.take_activity("n1", 7, vec![line("a", "1"), line("b", "1")]);
        hub.take_activity("n1", 7, vec![clear("b")]);
        // A window that resumed from its position: it may hold b's line from before it was away.
        let mut feed = crate::activity::Feed::default();
        let frames = feed.poll(&hub, |_| Sees::Yes);
        let mut got: Vec<(String, bool)> = frames
            .iter()
            .map(|f| {
                let l = AgentActivity::decode(f.payload.as_slice()).unwrap();
                let clear = crate::activity::is_clear(&l);
                (l.agent_id, clear)
            })
            .collect();
        got.sort();
        assert_eq!(
            got,
            [("n1/a".to_string(), false), ("n1/b".to_string(), true)]
        );
        assert_eq!(frames[0].kind, agora_protocol::frame::kinds::AGENT_ACTIVITY);
        assert!(frames[0].seq.is_none());
        // Within the look interval, and while nothing changed, nothing.
        hub.take_activity("n1", 7, vec![line("a", "2")]);
        assert!(
            feed.poll(&hub, |_| Sees::Yes).is_empty(),
            "the next look waits"
        );
        tokio::time::sleep(crate::activity::LOOK).await;
        let frames = feed.poll(&hub, |_| Sees::Yes);
        assert_eq!(frames.len(), 1);
        tokio::time::sleep(crate::activity::LOOK).await;
        assert!(feed.poll(&hub, |_| Sees::Yes).is_empty());
    }

    #[tokio::test]
    async fn a_window_sent_a_snapshot_is_sent_what_changed_after_it_a_clear_included() {
        let (hub, _) = hub_with("n1", &[("a", "p"), ("b", "p")]);
        hub.take_activity("n1", 7, vec![line("a", "1"), line("b", "1")]);
        // The snapshot is made from this view: field 63 holds both lines.
        let (view, _) = hub.view();
        assert!(view.agents["n1/a"].activity.is_some());
        let mut feed = crate::activity::Feed::after_snapshot(view.activity_version);
        // Before the window's first look, a's line is cleared.
        hub.take_activity("n1", 7, vec![clear("a")]);
        let frames = feed.poll(&hub, |_| Sees::Yes);
        assert_eq!(frames.len(), 1, "a's clear, and b's line not again");
        let got = AgentActivity::decode(frames[0].payload.as_slice()).unwrap();
        assert_eq!(got.agent_id, "n1/a");
        assert!(crate::activity::is_clear(&got));
        // Nothing changed after the snapshot: nothing.
        let mut quiet = crate::activity::Feed::after_snapshot(hub.view().0.activity_version);
        assert!(quiet.poll(&hub, |_| Sees::Yes).is_empty());
    }

    #[test]
    fn a_node_start_keeps_the_line_of_an_agent_it_takes_up_and_drops_the_others() {
        let (hub, sup) = hub_with("n1", &[]);
        more(&hub, &sup, "n1", 2, started_run("n1", "kept", 1));
        more(&hub, &sup, "n1", 3, started_run("n1", "gone", 2));
        hub.take_activity("n1", 7, vec![line("kept", "1"), line("gone", "1")]);
        let Body::NodeOnline(mut start) = online("n1") else {
            unreachable!()
        };
        start.retained_agent_runs = vec![agora_protocol::v1::RetainedAgentRun {
            agent_id: "kept".into(),
            run_id: vec![1; 16],
        }];
        more(&hub, &sup, "n1", 4, Body::NodeOnline(start));
        let (view, _) = hub.view();
        assert!(
            view.agents["n1/kept"].activity.is_some(),
            "the new link may have sent it already"
        );
        assert!(view.agents["n1/gone"].activity.is_none());
    }

    #[test]
    fn a_line_that_comes_before_its_agents_start_is_tried_again_and_reaches_the_windows() {
        let (hub, sup) = hub_with("n1", &[]);
        let mut link = LinkLines::default();
        // The node sent the line in a batch ahead of the agent's AgentStarted (a backlog, a resume): the hub cannot keep it yet.
        let sent = link.take(line("late", "src/lib.rs"), 0).unwrap();
        let unkept = hub.take_activity("n1", 7, vec![sent]);
        assert_eq!(unkept.len(), 1);
        assert_eq!(hub.activity_bell(), 0);
        link.retry(unkept, 0);
        assert!(link.waits());
        assert!(
            link.due(RATE_MS - 1).is_empty(),
            "tried again at the agent's next turn"
        );
        more(&hub, &sup, "n1", 2, started("n1", "late", "p"));
        let again = link.due(RATE_MS);
        assert_eq!(again.len(), 1);
        assert!(hub.take_activity("n1", 7, again).is_empty());
        let (lines, _) = all(&hub, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(
            (lines[0].agent_id.as_str(), lines[0].path.as_str()),
            ("n1/late", "src/lib.rs")
        );
        assert!(!link.waits());
        // A clear is never given back: there is nothing to take away from an agent the hub does not know.
        assert!(hub.take_activity("n1", 7, vec![clear("ghost")]).is_empty());
    }

    #[test]
    fn a_line_whose_agent_never_starts_is_tried_a_bounded_number_of_times_and_a_newer_line_replaces_it(
    ) {
        let (hub, _) = hub_with("n1", &[]);
        let mut link = LinkLines::default();
        let mut now = 0;
        let mut tries = 0;
        let mut unkept =
            hub.take_activity("n1", 7, vec![link.take(line("ghost", "1"), now).unwrap()]);
        while !unkept.is_empty() {
            link.retry(unkept, now);
            now += RATE_MS;
            let due = link.due(now);
            if due.is_empty() {
                break;
            }
            tries += 1;
            unkept = hub.take_activity("n1", 7, due);
        }
        assert_eq!(tries, u32::from(MAX_RETRIES));
        assert!(!link.waits());
        // A newer line from the node starts the count again, and is the one tried.
        let sent = link.take(line("ghost", "2"), now).unwrap();
        link.retry(hub.take_activity("n1", 7, vec![sent]), now);
        let due = link.due(now + RATE_MS);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].path, "2");
    }

    #[test]
    fn the_same_run_said_again_keeps_its_line_and_a_new_run_drops_it() {
        let (hub, sup) = hub_with("n1", &[]);
        more(&hub, &sup, "n1", 2, started_run("n1", "a", 1));
        assert!(hub
            .take_activity("n1", 7, vec![line("a", "src/lib.rs")])
            .is_empty());
        let (_, v1) = all(&hub, 0);
        // The node says the same run again (a resumed link, a node restart that kept the agent).
        more(&hub, &sup, "n1", 3, started_run("n1", "a", 1));
        assert_eq!(hub.activity_bell(), v1, "the windows are told nothing");
        let (lines, _) = all(&hub, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].path, "src/lib.rs");
        // A new run of the agent starts with no line.
        more(&hub, &sup, "n1", 4, started_run("n1", "a", 2));
        let (lines, _) = all(&hub, v1);
        assert_eq!(lines.len(), 1);
        assert!(crate::activity::is_clear(&lines[0]));
    }

    #[tokio::test]
    async fn a_window_looks_again_at_a_line_whose_agent_its_scope_has_not_met_yet() {
        let (hub, _) = hub_with("n1", &[("a", "p"), ("b", "p")]);
        hub.take_activity("n1", 7, vec![line("a", "1"), line("b", "1")]);
        let met = std::cell::Cell::new(false);
        let mut feed = crate::activity::Feed::default();
        let frames = feed.poll(&hub, |key| match key {
            "n1/b" if !met.get() => Sees::NotMetYet,
            _ => Sees::Yes,
        });
        assert_eq!(frames.len(), 1, "a's line now");
        tokio::time::sleep(crate::activity::LOOK).await;
        // The window read b's AgentStarted since: b's line goes now (a's is older than b's, so it is not sent again; a line newer
        // than the deferred one would be, and the window takes a repeat as it is).
        met.set(true);
        let frames = feed.poll(&hub, |_| Sees::Yes);
        let mut got: Vec<String> = frames
            .iter()
            .map(|f| {
                AgentActivity::decode(f.payload.as_slice())
                    .unwrap()
                    .agent_id
            })
            .collect();
        got.sort();
        assert_eq!(got, ["n1/b"]);
        tokio::time::sleep(crate::activity::LOOK).await;
        assert!(feed.poll(&hub, |_| Sees::Yes).is_empty());

        // An agent the window never meets: looked at a bounded number of times, then let go.
        hub.take_activity("n1", 9, vec![line("a", "2")]);
        let looks = std::cell::Cell::new(0u32);
        for _ in 0..MAX_DEFERRED_LOOKS + 3 {
            tokio::time::sleep(crate::activity::LOOK).await;
            feed.poll(&hub, |_| {
                looks.set(looks.get() + 1);
                Sees::NotMetYet
            });
        }
        assert_eq!(looks.get(), MAX_DEFERRED_LOOKS + 1);
    }

    /// ADR-0022: what a window's loop pays for the lines: the look while nothing changed (one atomic read), and the read after one
    /// agent's line changed (the hub's lock once, a walk of every agent's version, ended ones too, one line cloned), at 200 and 3000
    /// running agents and at 3000 running beside 3000 ended. Run with
    /// `cargo test -p agora-hub --release --lib measure_the_windows_look -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure_the_windows_look() {
        for (running, ended) in [(200usize, 0usize), (3000, 0), (3000, 3000)] {
            let names: Vec<String> = (0..running).map(|i| format!("a{i}")).collect();
            let gone: Vec<String> = (0..ended).map(|i| format!("e{i}")).collect();
            let hub = hub_with_ended("n1", &names, &gone);
            let lines: Vec<AgentActivity> = names.iter().map(|n| line(n, "src/lib.rs")).collect();
            hub.take_activity("n1", 7, lines);
            let (_, mut seen) = all(&hub, 0);
            let p50 = |mut v: Vec<u128>| {
                v.sort_unstable();
                v[v.len() / 2]
            };
            let mut idle = Vec::with_capacity(10_000);
            for _ in 0..10_000 {
                let t = std::time::Instant::now();
                let same = std::hint::black_box(hub.activity_bell()) == seen;
                idle.push(t.elapsed().as_nanos());
                assert!(same);
            }
            let mut changed = Vec::with_capacity(2_000);
            for i in 0..2_000u32 {
                hub.take_activity("n1", 7, vec![line("a7", &format!("src/{i}.rs"))]);
                let t = std::time::Instant::now();
                let (got, v, _) = hub.activity_after(seen, |_| Sees::Yes);
                changed.push(t.elapsed().as_nanos());
                assert_eq!(got.len(), 1);
                seen = v;
            }
            println!(
                "activity look, {running} running + {ended} ended agents: idle p50 {} ns, after one change p50 {} ns",
                p50(idle),
                p50(changed)
            );
        }
    }
}
