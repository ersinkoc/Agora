//! ADR-0173 (t-5974 step 2b): the hub tells a shared project's leader when one of its shared folders holds unleased or unpushed work
//! too long. The node looks and records `WorkspaceHeldChanged` (step 2a); the view keeps the latest per folder
//! (`View::workspace_held`); every minute this looks at each one and, through the same pure tracker the node uses for a one-machine
//! project (`agora_core::held::NoticeTracker`), posts a hub `MeshPost` (origin `hub`, from `workspace`).
//!
//! - **Only where the board is in use** (`Boards::board_in_use`, the rule a node's own board calls are answered by): there the node's
//!   look took its leases from this board and told nobody itself. On a project that lives on one machine its node tells.
//! - **Not said again in two thresholds:** a folder that still holds is said again by its node every threshold, so one older than two
//!   is taken as holding nothing (its node stopped, restarted, or its policy turned the look off).
//! - **Who is told:** the project's running leaders, else the running agents the event names (those working in that folder now),
//!   else nobody; each only on a machine that agreed on `workspace.held_notice.v1`.

use std::collections::{BTreeMap, BTreeSet};

use agora_core::held::{Held, NoticeTracker};

use super::*;

/// The sender a notice names, as the node's own notice for a one-machine project does (`agora_node::held_watch::NOTICE_FROM`).
pub(crate) const NOTICE_FROM: &str = "workspace";

/// The notice's body: data only (ADR-0173 decision 7), the same JSON as the node's own (`agora_node::held_watch::notice_body`; the
/// `agora` crate checks both give the same bytes).
pub fn notice_body(folder: &str, held: &Held, threshold_ms: u64, agents: &[String]) -> String {
    serde_json::json!({
        "workspace": "held",
        "folder": folder,
        "held_paths": held.held_paths,
        "first_paths": held.first_paths,
        "oldest_held_ms": held.oldest_held_ms,
        "ahead_commits": held.ahead_commits,
        "ahead_since_ms": held.ahead_since_ms,
        "threshold_ms": threshold_ms,
        "agents_working_here": agents,
    })
    .to_string()
}

impl Hub {
    /// One look at every folder the view keeps as holding; returns how many notices were sent.
    pub(crate) fn held_notice_tick(&self, tracker: &mut NoticeTracker, now_ms: u64) -> usize {
        let (view, _) = self.view();
        // Nothing holds (the usual minute): no copy of the view, and the tracker forgets what it told.
        if view.workspace_held.is_empty() {
            tracker.keep_only(&BTreeSet::new());
            return 0;
        }
        let view = view.shown().into_owned();
        let mut kept = BTreeSet::new();
        let mut in_use: BTreeMap<String, bool> = BTreeMap::new();
        let mut sent = 0;
        for (key, (e, at_ms)) in &view.workspace_held {
            let Some((node, workspace_id)) = crate::projection::split_key(key) else {
                continue;
            };
            let Some(workspace) = view.workspaces.get(key) else {
                continue;
            };
            let project = agora_core::fold_project_id(&workspace.project_id).into_owned();
            if project.is_empty() {
                continue;
            }
            let shared = *in_use
                .entry(project.clone())
                .or_insert_with(|| self.held_board_in_use(&project, now_ms));
            // Not said again within two thresholds: its node no longer says it holds.
            let fresh = now_ms.saturating_sub(*at_ms) <= e.threshold_ms.saturating_mul(2);
            if !shared || !fresh {
                continue;
            }
            kept.insert(key.clone());
            let held = Held {
                held_paths: e.held_paths,
                first_paths: e.first_paths.clone(),
                oldest_held_ms: e.oldest_held_ms,
                ahead_commits: e.ahead_commits,
                ahead_since_ms: e.ahead_since_ms,
            };
            let running = |id: &String| view.agents.get(id).is_some_and(|a| a.running);
            let leaders = view
                .teams
                .iter()
                .filter(|((_, p), _)| *p == project)
                .flat_map(|(_, team)| {
                    team.members
                        .iter()
                        .filter(|(_, (role, _))| {
                            *role == agora_protocol::v1::TeamRole::Leader as i32
                        })
                        .map(|((node, agent, _), _)| format!("{node}/{agent}"))
                        .collect::<Vec<_>>()
                })
                .filter(running)
                .collect();
            let to = tracker.recipients(now_ms, key, &held, e.threshold_ms, leaders, || {
                e.agent_ids
                    .iter()
                    .map(|a| crate::projection::qualified(node, a))
                    .filter(running)
                    .collect()
            });
            if to.is_empty() {
                continue;
            }
            let folder = workspace_id
                .strip_prefix("directory:")
                .unwrap_or(workspace_id);
            let body = notice_body(folder, &held, e.threshold_ms, &e.agent_ids);
            for agent in to {
                let Some((to_node, local)) = crate::projection::split_key(&agent) else {
                    continue;
                };
                // Only to a machine that agreed on the notice (agent-224, the plan's review), as the plan-limit notice goes only to one
                // that agreed on its view.
                if !self
                    .router()
                    .has_capability(to_node, agora_protocol::handshake::WORKSPACE_HELD_NOTICE_V1)
                {
                    continue;
                }
                let post = agora_protocol::v1::CommandRequest {
                    command: Some(agora_protocol::v1::command_request::Command::MeshPost(
                        agora_protocol::v1::MeshPost {
                            to: local.to_string(),
                            body: body.clone(),
                            origin: crate::ca::RESERVED_HUB_ID.to_string(),
                            from_agent: NOTICE_FROM.to_string(),
                            ..Default::default()
                        },
                    )),
                    ..Default::default()
                };
                // Best effort, like the plan-limit notices: a node that is gone does not get its copy.
                if self.router().send(to_node, post).is_ok() {
                    sent += 1;
                }
            }
        }
        tracker.keep_only(&kept);
        sent
    }

    /// Whether `project`'s board is in use now, the board restored first as a node's own call would restore it.
    fn held_board_in_use(&self, project: &str, now_ms: u64) -> bool {
        let mut guard = self.lock();
        let Ok((_, notices)) = self.restore_board(&mut guard, project, now_ms) else {
            return false;
        };
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        self.boards.board_in_use(&guard.view, project, now_ms)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::server::now_ms;
    use agora_protocol::handshake::{Support, WORKSPACE_HELD_NOTICE_V1};
    use agora_protocol::v1::event::Body;
    use agora_protocol::v1::{
        AgentStarted, Event, Hello, NodeOnline, Resume, Role, WorkspaceHeldChanged,
        WorkspaceRegistered,
    };
    use prost::Message;

    const P: &str = "github.com/acme/app#a1b2";
    const T: u64 = 2 * 60 * 60 * 1000;
    const MIN: u64 = 60 * 1000;

    /// Machines that state their events to the hub, each over a link that agreed on `workspace.held_notice.v1`.
    struct Bed {
        hub: Hub,
        seq: BTreeMap<String, u64>,
    }

    impl Bed {
        fn new() -> Self {
            Self {
                hub: Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
                seq: BTreeMap::new(),
            }
        }

        fn say(&mut self, node: &str, at_ms: u64, body: Body) {
            let sup = Support {
                generations: vec![1],
                capabilities: vec![WORKSPACE_HELD_NOTICE_V1.into()],
                required: vec![],
            };
            let mut session = crate::session::NodeSession::new(self.hub.store(), node, &sup);
            session
                .hello(
                    &Hello {
                        role: Role::Node as i32,
                        protocol_generations: vec![1],
                        capabilities: vec![WORKSPACE_HELD_NOTICE_V1.into()],
                        build: "t".into(),
                        ..Default::default()
                    },
                    0,
                )
                .unwrap();
            session.resume(&Resume::default()).unwrap();
            let seq = self.seq.entry(node.to_string()).or_default();
            *seq += 1;
            let ev = Event {
                producer_id: node.into(),
                seq: *seq,
                at_ms,
                body: Some(body),
            };
            self.hub.ingest(&mut session, &ev.encode_to_vec()).unwrap();
        }

        /// `node` online, with `project` in a selected folder `/w` and agents `agents` running there.
        fn machine(&mut self, node: &str, project: &str, agents: &[&str], now: u64) {
            self.say(
                node,
                now,
                Body::NodeOnline(NodeOnline {
                    node_id: node.into(),
                    hostname: node.into(),
                    ..Default::default()
                }),
            );
            self.say(
                node,
                now,
                Body::WorkspaceRegistered(WorkspaceRegistered {
                    workspace_id: "directory:/w".into(),
                    node_id: node.into(),
                    project_id: project.into(),
                    path: "/w".into(),
                    ..Default::default()
                }),
            );
            for a in agents {
                self.say(
                    node,
                    now,
                    Body::AgentStarted(AgentStarted {
                        node_id: node.into(),
                        agent_id: (*a).into(),
                        kind: "shell".into(),
                        project_id: project.into(),
                        ..Default::default()
                    }),
                );
            }
        }

        fn held(&mut self, node: &str, at_ms: u64, paths: u32) {
            self.held_since(node, at_ms, paths, at_ms.saturating_sub(T));
        }

        fn held_since(&mut self, node: &str, at_ms: u64, paths: u32, oldest_held_ms: u64) {
            self.say(
                node,
                at_ms,
                Body::WorkspaceHeldChanged(WorkspaceHeldChanged {
                    workspace_id: "directory:/w".into(),
                    held_paths: paths,
                    first_paths: (0..paths.min(10)).map(|i| format!("f{i}")).collect(),
                    oldest_held_ms,
                    threshold_ms: T,
                    agent_ids: vec!["agent-1".into(), "agent-2".into()],
                    ..Default::default()
                }),
            );
        }
    }

    fn posts(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
    ) -> Vec<agora_protocol::v1::MeshPost> {
        let mut out = Vec::new();
        while let Ok(crate::router::ToNode::Command { request, .. }) = rx.try_recv() {
            if let Some(agora_protocol::v1::command_request::Command::MeshPost(p)) = request.command
            {
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn fresh_reports_keep_a_quiet_shared_folder_alive_until_its_fourth_threshold() {
        let mut bed = Bed::new();
        let now = now_ms();
        bed.machine("n1", P, &["agent-1", "agent-2"], now);
        bed.machine("n2", P, &[], now);
        bed.held("n1", now, 3);
        let (_link, mut rx) = bed
            .hub
            .router()
            .register_with_capabilities("n1", vec![WORKSPACE_HELD_NOTICE_V1.into()]);
        let mut tracker = NoticeTracker::new();
        assert_eq!(bed.hub.held_notice_tick(&mut tracker, now + MIN), 2);
        let sent = posts(&mut rx);
        let to: BTreeSet<&str> = sent.iter().map(|p| p.to.as_str()).collect();
        assert_eq!(to, BTreeSet::from(["agent-1", "agent-2"]));
        let p = &sent[0];
        assert_eq!(
            (p.origin.as_str(), p.from_agent.as_str()),
            ("hub", "workspace")
        );
        let body: serde_json::Value = serde_json::from_str(&p.body).unwrap();
        assert_eq!(
            (
                body["workspace"].as_str(),
                body["folder"].as_str(),
                body["held_paths"].as_u64()
            ),
            (Some("held"), Some("/w"), Some(3))
        );
        assert_eq!(body["agents_working_here"][1], "agent-2");
        // The same a minute later: nothing.
        assert_eq!(bed.hub.held_notice_tick(&mut tracker, now + 2 * MIN), 0);
        // The node refreshes the same work every threshold. Its clock does not change.
        for n in 1..=4 {
            bed.held_since("n1", now + n * T, 3, now - T);
            let count = bed.hub.held_notice_tick(&mut tracker, now + n * T + MIN);
            assert_eq!(count, if n == 4 { 2 } else { 0 });
        }
        bed.held("n1", now + 5 * T, 4);
        assert_eq!(bed.hub.held_notice_tick(&mut tracker, now + 5 * T + MIN), 2);
    }

    #[test]
    fn a_machine_that_did_not_agree_gets_no_notice() {
        let mut bed = Bed::new();
        let now = now_ms();
        bed.machine("n1", P, &["agent-1", "agent-2"], now);
        bed.machine("n2", P, &[], now);
        bed.held("n1", now, 1);
        let (_link, mut rx) = bed.hub.router().register_with_capabilities("n1", vec![]);
        let mut tracker = NoticeTracker::new();
        assert_eq!(bed.hub.held_notice_tick(&mut tracker, now + MIN), 0);
        assert!(posts(&mut rx).is_empty());
    }

    #[test]
    fn a_folder_not_said_again_within_two_thresholds_is_told_no_more() {
        let mut bed = Bed::new();
        let now = now_ms();
        bed.machine("n1", P, &["agent-1", "agent-2"], now);
        bed.machine("n2", P, &[], now);
        bed.held("n1", now, 1);
        let (_link, mut rx) = bed
            .hub
            .router()
            .register_with_capabilities("n1", vec![WORKSPACE_HELD_NOTICE_V1.into()]);
        let mut tracker = NoticeTracker::new();
        assert_eq!(bed.hub.held_notice_tick(&mut tracker, now + 2 * T + 1), 0);
        assert!(posts(&mut rx).is_empty());
    }

    #[test]
    fn a_project_on_one_machine_is_its_nodes_to_tell_and_an_empty_event_clears_the_folder() {
        let mut bed = Bed::new();
        let now = now_ms();
        bed.machine("n1", P, &["agent-1", "agent-2"], now);
        bed.machine("n2", "github.com/acme/other#c3d4", &[], now);
        bed.held("n1", now, 4);
        let (_link, mut rx) = bed
            .hub
            .router()
            .register_with_capabilities("n1", vec![WORKSPACE_HELD_NOTICE_V1.into()]);
        let mut tracker = NoticeTracker::new();
        assert_eq!(bed.hub.held_notice_tick(&mut tracker, now + MIN), 0);
        assert!(posts(&mut rx).is_empty());
        assert_eq!(bed.hub.view().0.workspace_held.len(), 1);
        bed.held("n1", now + MIN, 0);
        assert!(bed.hub.view().0.workspace_held.is_empty());
    }
}
