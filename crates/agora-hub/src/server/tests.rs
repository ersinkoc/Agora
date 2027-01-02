use super::*;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod project_notice_scope_tests {
    use super::*;
    use crate::store::EventStore;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn page(project: &str) -> Frame {
        frame(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                request_id: project.into(),
                command: Some(command_request::Command::ProjectNoticesPage(
                    v1::ProjectNoticesPage {
                        project_id: project.into(),
                        limit: 50,
                        ..Default::default()
                    },
                )),
                ..Default::default()
            }
            .encode_to_vec(),
        )
    }

    async fn response(
        window: &mut Conn<tokio::io::DuplexStream>,
        project: &str,
    ) -> command_response::Result {
        window.send(&page(project)).await.unwrap();
        loop {
            let frame = window.recv().await.unwrap().unwrap();
            if frame.stream_id == STREAM_COMMANDS {
                let result = v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
                assert_eq!(result.request_id, project);
                return result.result.unwrap();
            }
        }
    }

    #[tokio::test]
    async fn a_member_pages_visible_project_notices_and_revocation_ends_the_read() {
        tokio::time::timeout(Duration::from_secs(10), async {
            let hub =
                Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
            let now = now_ms();
            for project in ["visible", "hidden"] {
                crate::project_notice::set_settings(
                    hub.store(),
                    &v1::ProjectNoticesSettingsSet {
                        project_id: project.into(),
                        channel: "#build".into(),
                        ..Default::default()
                    },
                    project,
                )
                .unwrap()
                .unwrap();
                let (key, value) =
                    crate::project_notice::pending(hub.store(), project, "t-1", 1, now)
                        .unwrap()
                        .unwrap();
                hub.store().set_setting(&key, &value).unwrap();
            }

            let authorized = Arc::new(AtomicBool::new(true));
            let (client, server) = tokio::io::duplex(64 * 1024);
            let (mut window, serving) = {
                let connected = agora_protocol::ws::connect(client, "ws://localhost/");
                let serve_hub = Arc::clone(&hub);
                let authorized = Arc::clone(&authorized);
                let serving = tokio::spawn(async move {
                    let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                    let sub = v1::Subscribe {
                        scoped_shared_boards: true,
                        ..Default::default()
                    };
                    let access = || {
                        let projects = if authorized.load(Ordering::Acquire) {
                            ["machine/visible".into()].into_iter().collect()
                        } else {
                            Default::default()
                        };
                        Some(crate::users::Access {
                            role: crate::users::Role::Member,
                            user: "member".into(),
                            projects: Some(projects),
                            session: String::new(),
                            session_key: None,
                        })
                    };
                    serve_client_loop(
                        conn,
                        &serve_hub,
                        frame(STREAM_EVENTS, kinds::SUBSCRIBE, sub.encode_to_vec()),
                        &access,
                        &mut Vec::new(),
                    )
                    .await
                });
                (connected.await.unwrap(), serving)
            };

            let command_response::Result::Ok(ok) = response(&mut window, "visible").await else {
                panic!("the granted project notice page was refused");
            };
            let Some(command_ok::Result::ProjectNoticesPage(notice_page)) = ok.result else {
                panic!("the project page did not return notices");
            };
            assert_eq!(
                notice_page.notices,
                [v1::ProjectNotice {
                    notice_id: crate::project_notice::notice_id("visible", "t-1", 1, "#build"),
                    project_id: "visible".into(),
                    task_id: "t-1".into(),
                    report_revision: 1,
                    accepted_ms: now,
                    channel: "#build".into(),
                    created_ms: now,
                }]
            );
            assert!(matches!(response(&mut window, "hidden").await,
                command_response::Result::Err(e) if e.code == "auth.forbidden"));

            for project in ["hidden", "visible"] {
                hub.emit_for_test(
                    v1::event::Body::ProjectNoticesChanged(v1::ProjectNoticesChanged {
                        project_id: project.into(),
                    }),
                    now,
                )
                .unwrap();
            }
            loop {
                let frame = window.recv().await.unwrap().unwrap();
                if frame.kind != kinds::POSITIONED_EVENT {
                    continue;
                }
                let event = v1::PositionedEvent::decode(frame.payload.as_slice()).unwrap();
                if let Some(v1::event::Body::ProjectNoticesChanged(hint)) =
                    event.event.and_then(|e| e.body)
                {
                    assert_eq!(hint.project_id, "visible");
                    break;
                }
            }

            authorized.store(false, Ordering::Release);
            let _ = window.send(&page("visible")).await;
            assert!(matches!(serving.await.unwrap(), Err(ServeError::Refused)));
            assert!(!matches!(window.recv().await, Ok(Some(_))));
        })
        .await
        .unwrap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod snapshot_budget_tests {
    use super::*;
    use crate::scope::Scope;
    use v1::event::Body;

    const SNAPSHOT_POS: u64 = 500;

    fn record(view: &mut View, pos: u64, node: &str, body: Body) -> v1::PositionedEvent {
        let event = v1::Event {
            producer_id: node.into(),
            body: Some(body),
            ..Default::default()
        };
        view.apply_at(pos, &event);
        v1::PositionedEvent {
            pos,
            event: Some(event),
        }
    }

    fn fixture(binary: &str) -> View {
        let mut view = View::default();
        record(
            &mut view,
            1,
            "n1",
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                binary: binary.into(),
                ..Default::default()
            }),
        );
        record(
            &mut view,
            2,
            "n1",
            Body::AgentStarted(v1::AgentStarted {
                node_id: "n1".into(),
                agent_id: "sender".into(),
                project_id: "p".into(),
                ..Default::default()
            }),
        );
        record(
            &mut view,
            3,
            "n1",
            Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "pad".into(),
                agent_id: "sender".into(),
                // Keep the padding in the same protobuf length-varint range through the 1 MiB boundary.
                detail: "x".repeat(512 * 1024),
                ..Default::default()
            }),
        );
        view
    }

    fn say(view: &mut View, pos: u64, node: &str, from: &str, body: &str) -> v1::PositionedEvent {
        record(
            view,
            pos,
            node,
            Body::MessagePosted(v1::MessagePosted {
                message_id: format!("m-{pos}"),
                from_agent_id: from.into(),
                to: "sender".into(),
                body: body.into(),
            }),
        )
    }

    fn wire_size(message: &v1::PositionedEvent) -> usize {
        v1::Snapshot {
            recent_messages: vec![message.clone()],
            ..Default::default()
        }
        .encoded_len()
    }

    fn padding(view: &mut View) -> &mut String {
        let Some(approval) = view.approvals.get_mut("n1/pad") else {
            panic!("fixture approval is missing");
        };
        &mut approval.detail
    }

    fn leave_space(view: &mut View, bytes: usize, snapshot: impl Fn(&View) -> v1::Snapshot) {
        let mut base = View {
            messages: Arc::default(),
            ..view.clone()
        };
        let additional = DEFAULT_MAX_PAYLOAD - bytes - snapshot(&base).encoded_len();
        let detail = "x".repeat(additional);
        padding(view).push_str(&detail);
        padding(&mut base).push_str(&detail);
        assert_eq!(snapshot(&base).encoded_len(), DEFAULT_MAX_PAYLOAD - bytes);
    }

    #[test]
    fn a_full_snapshot_leaves_task_metadata_for_positioned_replay() {
        let mut view = fixture("");
        view.messages = Arc::default();
        record(
            &mut view,
            5,
            crate::ca::RESERVED_HUB_ID,
            Body::TaskChanged(v1::TaskChanged {
                task_id: "t-1".into(),
                project_id: "p".into(),
                title: "Review this".into(),
                claimed_by_agent_id: "n1/a".into(),
                done: false,
                owner_redacted: false,
                flow_run: None,
                reviews: None,
            }),
        );
        let snapshot = |view: &View| snapshot_of(view, SNAPSHOT_POS);
        leave_space(&mut view, 0, snapshot);
        view.review_projects.insert("p".into());
        view.task_reviews.insert(
            "p/t-1".into(),
            v1::TaskReview {
                report_revision: 1,
                state: v1::TaskReviewState::Pending as i32,
                reporting_agent_id: "n1/a".into(),
                ..Default::default()
            },
        );
        record(
            &mut view,
            6,
            crate::ca::RESERVED_HUB_ID,
            Body::TaskParentLinked(v1::TaskParentLinked {
                project_id: "p".into(),
                task_id: "t-1".into(),
                parent_task_id: "t-2".into(),
            }),
        );
        // The project's Review mark cannot follow the snapshot, so it is fitted before the tasks (G020 follow-up): it takes the room the
        // task had, and the task follows the snapshot at its position with its review and its parent.
        let (result, events) = fitted_snapshot(&view, SNAPSHOT_POS, true, None);
        assert!(result.encoded_len() <= DEFAULT_MAX_PAYLOAD);
        assert_eq!(result.review_enabled_project_ids, ["p"]);
        assert!(result.tasks.is_empty());
        let bodies: Vec<_> = events.iter().filter_map(|e| e.body.as_ref()).collect();
        assert!(bodies
            .iter()
            .any(|b| matches!(b, Body::TaskChanged(t) if t.task_id == "t-1" && !t.done)));
        assert!(
            bodies.iter().any(|b| matches!(b,
            Body::TaskParentLinked(link) if link.task_id == "t-1" && link.parent_task_id == "t-2"))
        );
    }

    #[test]
    fn snapshot_history_counts_the_complete_protobuf_element_at_the_boundary() {
        let mut view = fixture("");
        let message = say(&mut view, 128, "n1", "sender", &"a".repeat(256));
        let snapshot = |view: &View| snapshot_of(view, SNAPSHOT_POS);
        leave_space(&mut view, wire_size(&message), snapshot);

        let exact = snapshot(&view);
        assert_eq!(exact.encoded_len(), DEFAULT_MAX_PAYLOAD);
        assert_eq!(exact.recent_messages, [message]);

        padding(&mut view).push('x');
        let short = snapshot(&view);
        assert!(short.recent_messages.is_empty());
        assert!(short.encoded_len() <= DEFAULT_MAX_PAYLOAD);
    }

    #[test]
    fn snapshot_history_stops_at_the_first_message_that_does_not_fit() {
        let mut view = fixture("");
        let old = say(&mut view, 128, "n1", "sender", "older");
        say(&mut view, 129, "n1", "sender", &"x".repeat(16 * 1024));
        let newest = say(&mut view, 130, "n1", "sender", "newest");
        let snapshot = |view: &View| snapshot_of(view, SNAPSHOT_POS);
        leave_space(&mut view, wire_size(&old) + wire_size(&newest), snapshot);

        let result = snapshot(&view);
        assert!(result.encoded_len() <= DEFAULT_MAX_PAYLOAD);
        assert_eq!(result.recent_messages, [newest]);
    }

    #[test]
    fn a_member_budgets_only_its_project_and_sender_copies() {
        let mut view = fixture("/opt/releases/agora");
        record(
            &mut view,
            4,
            "n1",
            Body::AgentStarted(v1::AgentStarted {
                node_id: "n1".into(),
                agent_id: "other".into(),
                project_id: "private".into(),
                ..Default::default()
            }),
        );
        let visible = say(
            &mut view,
            128,
            "n1",
            "sender",
            &"shared project ".repeat(10),
        );
        say(&mut view, 129, "n1", "other", &"p".repeat(1024));
        say(&mut view, 130, "n1", "n2/remote", &"r".repeat(1024));
        let member = |view: &View| {
            let scope = Scope::from_view(["n1/p".into()].into(), view);
            snapshot_of(&scope.filter_view(view), SNAPSHOT_POS)
        };
        leave_space(&mut view, wire_size(&visible), member);
        assert!(snapshot_of(&view, SNAPSHOT_POS).recent_messages.is_empty());

        let result = member(&view);
        assert_eq!(result.encoded_len(), DEFAULT_MAX_PAYLOAD);
        assert_eq!(result.recent_messages, [visible]);
        assert_eq!(result.nodes[0].binary, "agora");
        assert_eq!(result.agents.len(), 1);
        assert_eq!(result.agents[0].agent_id, "n1/sender");
    }

    fn hub_task(id: &str, title: String) -> Body {
        Body::TaskChanged(v1::TaskChanged {
            task_id: id.into(),
            project_id: "p".into(),
            title,
            claimed_by_agent_id: "n1/sender".into(),
            done: false,
            owner_redacted: false,
            flow_run: None,
            reviews: None,
        })
    }

    fn hub_lease(path: String) -> Body {
        Body::LeaseGranted(v1::LeaseGranted {
            agent_id: "n1/sender".into(),
            path,
            expires_at_ms: u64::MAX,
        })
    }

    /// G020: what a window holds after the snapshot and the events that follow it at its position, as both clients fold them: tasks by
    /// (project, id) and leases by (agent, path), in the order they came.
    fn received(
        snapshot: &v1::Snapshot,
        events: &[v1::Event],
    ) -> (Vec<(String, String)>, Vec<String>) {
        let mut tasks: Vec<_> = snapshot
            .tasks
            .iter()
            .map(|t| (t.task_id.clone(), t.title.clone()))
            .collect();
        let mut leases: Vec<_> = snapshot.leases.iter().map(|l| l.path.clone()).collect();
        for e in events {
            assert_eq!(e.producer_id, crate::ca::RESERVED_HUB_ID);
            match &e.body {
                Some(Body::TaskChanged(t)) => tasks.push((t.task_id.clone(), t.title.clone())),
                Some(Body::LeaseGranted(l)) => leases.push(l.path.clone()),
                _ => {}
            }
        }
        tasks.sort();
        leases.sort();
        (tasks, leases)
    }

    /// G020: every frame a window is sent at connect fits one frame: the snapshot and each event after it.
    fn assert_frames_fit(snapshot: &v1::Snapshot, events: &[v1::Event], pos: u64) {
        assert!(
            snapshot.encoded_len() <= DEFAULT_MAX_PAYLOAD,
            "snapshot of {} bytes",
            snapshot.encoded_len()
        );
        for e in events {
            let p = v1::PositionedEvent {
                pos,
                event: Some(e.clone()),
            };
            assert!(
                p.encoded_len() <= DEFAULT_MAX_PAYLOAD,
                "event of {} bytes",
                p.encoded_len()
            );
        }
    }

    /// G020, the audit's two proofs: two 600 KiB lease paths, and 70 tasks with 16 KiB titles, made the snapshot 1.2 MiB and no window
    /// connected. The snapshot now fits one frame, and the tasks and leases that did not fit follow it, each whole.
    #[test]
    fn long_lease_paths_and_task_titles_follow_the_snapshot_whole() {
        let mut view = fixture("");
        let mut pos = 10;
        let mut want_tasks = Vec::new();
        let mut want_leases = Vec::new();
        for i in 0..70 {
            let title = format!("{i:02}{}", "t".repeat(16 * 1024));
            pos += 1;
            record(
                &mut view,
                pos,
                crate::ca::RESERVED_HUB_ID,
                hub_task(&format!("t-{i:02}"), title.clone()),
            );
            want_tasks.push((format!("t-{i:02}"), title));
        }
        pos += 1;
        record(
            &mut view,
            pos,
            crate::ca::RESERVED_HUB_ID,
            hub_task("t-short", "short".into()),
        );
        want_tasks.push(("t-short".into(), "short".into()));
        for i in 0..2 {
            let path = format!("src/{i}{}", "a".repeat(600 * 1024));
            pos += 1;
            record(
                &mut view,
                pos,
                crate::ca::RESERVED_HUB_ID,
                hub_lease(path.clone()),
            );
            want_leases.push(path);
        }
        pos += 1;
        record(
            &mut view,
            pos,
            crate::ca::RESERVED_HUB_ID,
            hub_lease("src/x.rs".into()),
        );
        want_leases.push("src/x.rs".into());
        // The parent of a task that did not fit follows its task.
        pos += 1;
        record(
            &mut view,
            pos,
            crate::ca::RESERVED_HUB_ID,
            Body::TaskParentLinked(v1::TaskParentLinked {
                project_id: "p".into(),
                task_id: "t-03".into(),
                parent_task_id: "t-short".into(),
            }),
        );
        want_tasks.sort();
        want_leases.sort();
        for owner in [true, false] {
            let (snapshot, events) = fitted_snapshot(&view, SNAPSHOT_POS, owner, None);
            assert_frames_fit(&snapshot, &events, SNAPSHOT_POS);
            // The short ones are in the snapshot; the long ones are not.
            assert_eq!(snapshot.tasks.len(), 1);
            assert_eq!(snapshot.leases.len(), 1);
            assert_eq!(
                received(&snapshot, &events),
                (want_tasks.clone(), want_leases.clone())
            );
            // In order: the tasks in the view's order, each followed by its metadata, then the leases.
            let order: Vec<_> = events
                .iter()
                .filter_map(|e| match &e.body {
                    Some(Body::TaskChanged(t)) => Some(t.task_id.clone()),
                    Some(Body::LeaseGranted(l)) => Some(l.path[..5].to_string()),
                    _ => None,
                })
                .collect();
            let mut want_order: Vec<_> = (0..70).map(|i| format!("t-{i:02}")).collect();
            want_order.extend(["src/0".to_string(), "src/1".to_string()]);
            assert_eq!(order, want_order);
            let changed = events
                .iter()
                .position(|e| matches!(&e.body, Some(Body::TaskChanged(t)) if t.task_id == "t-03"))
                .unwrap();
            assert!(matches!(&events[changed + 1].body,
                Some(Body::TaskParentLinked(l)) if l.task_id == "t-03" && l.parent_task_id == "t-short"));
        }
        // A member's window too, from its own cut.
        let scope = Scope::from_view(["n1/p".into()].into(), &view);
        let (snapshot, events) =
            fitted_snapshot(&scope.filter_view(&view), SNAPSHOT_POS, true, None);
        assert_frames_fit(&snapshot, &events, SNAPSHOT_POS);
    }

    /// G020: a title or path too long for even its own frame is cut on a character boundary, ending in the marker; the rest of it is
    /// what the window gets.
    #[test]
    fn a_text_too_long_for_its_own_frame_is_cut_with_a_marker() {
        let mut view = fixture("");
        let title = "é".repeat(DEFAULT_MAX_PAYLOAD);
        let path = format!("src/{}", "b".repeat(DEFAULT_MAX_PAYLOAD + 7));
        record(
            &mut view,
            11,
            crate::ca::RESERVED_HUB_ID,
            hub_task("t-1", title.clone()),
        );
        record(
            &mut view,
            12,
            crate::ca::RESERVED_HUB_ID,
            hub_lease(path.clone()),
        );
        let (snapshot, events) = fitted_snapshot(&view, SNAPSHOT_POS, true, None);
        assert_frames_fit(&snapshot, &events, SNAPSHOT_POS);
        let (tasks, leases) = received(&snapshot, &events);
        let cut = &tasks[0].1;
        assert!(cut.ends_with(CUT_MARK) && cut.len() < title.len());
        assert!(title.starts_with(cut.trim_end_matches(CUT_MARK)));
        assert!(leases[0].ends_with(CUT_MARK));
        assert!(path.starts_with(leases[0].trim_end_matches(CUT_MARK)));
        // Cut only as much as needed: a few bytes of frame room at most.
        let p = |e: &v1::Event| {
            v1::PositionedEvent {
                pos: SNAPSHOT_POS,
                event: Some(e.clone()),
            }
            .encoded_len()
        };
        for e in &events {
            assert!(p(e) > DEFAULT_MAX_PAYLOAD - 8, "event of {} bytes", p(e));
        }
    }

    /// G020 follow-up: a board big enough to fill the frame does not crowd out what cannot follow the snapshot. The recent messages
    /// (their own 256 KiB at most) are fitted before the tasks, so every one of them is in the snapshot; the tasks that do not fit
    /// follow it as events, and every task still arrives.
    #[test]
    fn a_big_board_does_not_crowd_out_the_recent_messages() {
        let mut view = fixture("");
        let mut pos = 10;
        let mut said = Vec::new();
        for i in 0..20 {
            pos += 1;
            said.push(
                say(
                    &mut view,
                    pos,
                    "n1",
                    "n1/sender",
                    &format!("note {i} {}", "m".repeat(2_000)),
                )
                .pos,
            );
        }
        // Short tasks, far more than the frame left after the fixture's padding can hold.
        for i in 0..20_000 {
            pos += 1;
            record(
                &mut view,
                pos,
                crate::ca::RESERVED_HUB_ID,
                hub_task(&format!("t-{i}"), format!("task {i}")),
            );
        }
        let (snapshot, events) = fitted_snapshot(&view, pos, true, None);
        assert_frames_fit(&snapshot, &events, pos);
        let kept: Vec<u64> = snapshot.recent_messages.iter().map(|m| m.pos).collect();
        assert_eq!(kept, said, "every recent message is in the snapshot");
        let (tasks, _) = received(&snapshot, &events);
        assert_eq!(
            tasks.len(),
            20_000,
            "every task arrives, in the snapshot or after it"
        );
        assert!(
            snapshot.tasks.len() < 20_000,
            "the board did not all fit: the test needs a bigger board"
        );
    }

    /// G020 follow-up: when the lists without a fitting of their own are over the frame, every pending approval is still in the
    /// snapshot (a card left out could not be answered from that window); the machines and agents are what is left out.
    #[test]
    fn every_pending_approval_survives_a_core_over_the_frame() {
        let mut view = View::default();
        let mut pos = 0;
        let mut at = |view: &mut View, producer: &str, body: Body| {
            pos += 1;
            record(view, pos, producer, body);
        };
        for n in 0..4 {
            let node = format!("n{n}");
            // Together the machines' entries take nearly the whole frame (an owner's window sees each binary's full path).
            at(
                &mut view,
                &node,
                Body::NodeOnline(v1::NodeOnline {
                    node_id: node.clone(),
                    binary: "b".repeat(260_000),
                    ..Default::default()
                }),
            );
            for a in 0..8 {
                at(
                    &mut view,
                    &node,
                    Body::AgentStarted(v1::AgentStarted {
                        node_id: node.clone(),
                        agent_id: format!("a{a}"),
                        project_id: "p".into(),
                        ..Default::default()
                    }),
                );
                // As long as the node lets an agent's request be.
                at(
                    &mut view,
                    &node,
                    Body::ApprovalRequested(v1::ApprovalRequested {
                        approval_id: format!("ap{a}"),
                        agent_id: format!("a{a}"),
                        action: "x".repeat(512),
                        detail: "d".repeat(4 * 1024),
                        ..Default::default()
                    }),
                );
            }
        }
        assert_eq!(view.approvals.len(), 32);
        for owner in [true, false] {
            let (snapshot, events) = fitted_snapshot(&view, pos, owner, None);
            assert_frames_fit(&snapshot, &events, pos);
            assert_eq!(snapshot.approvals.len(), 32, "owner {owner}");
            if owner {
                assert!(
                    snapshot.nodes.len() < 4,
                    "the machines were what did not fit"
                );
            }
        }
    }

    /// A small deterministic generator for the property test (no dependency for it).
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, below: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) % below.max(1)
        }

        /// Mostly short, sometimes kilobytes, now and then more than a frame.
        fn len(&mut self) -> usize {
            match self.next(10) {
                0 => self.next(2 * DEFAULT_MAX_PAYLOAD as u64) as usize,
                1 | 2 => self.next(64 * 1024) as usize,
                _ => self.next(200) as usize,
            }
        }
    }

    /// G020: whatever the view holds, the snapshot a window gets is at most one frame, each event after it too, and every task and
    /// lease reaches the window (cut only when it is over a frame by itself).
    #[test]
    fn every_snapshot_and_its_overflow_fit_one_frame() {
        let mut rng = Lcg(0x6020);
        for round in 0..24 {
            let mut view = View::default();
            let mut pos = 0;
            let mut at = |view: &mut View, producer: &str, body: Body| {
                pos += 1;
                record(view, pos, producer, body);
            };
            for n in 0..1 + rng.next(3) {
                let node = format!("n{n}");
                at(
                    &mut view,
                    &node,
                    Body::NodeOnline(v1::NodeOnline {
                        node_id: node.clone(),
                        binary: "b".repeat(rng.len()),
                        ..Default::default()
                    }),
                );
                for a in 0..rng.next(4) {
                    at(
                        &mut view,
                        &node,
                        Body::AgentStarted(v1::AgentStarted {
                            node_id: node.clone(),
                            agent_id: format!("a{a}"),
                            project_id: "p".into(),
                            launch_options: vec!["o".repeat(rng.len())],
                            ..Default::default()
                        }),
                    );
                    at(
                        &mut view,
                        &node,
                        Body::ApprovalRequested(v1::ApprovalRequested {
                            approval_id: format!("ap{a}"),
                            agent_id: format!("a{a}"),
                            detail: "d".repeat(rng.len()),
                            ..Default::default()
                        }),
                    );
                }
            }
            let mut want_tasks = 0;
            for t in 0..rng.next(40) {
                at(
                    &mut view,
                    crate::ca::RESERVED_HUB_ID,
                    hub_task(&format!("t-{t}"), "t".repeat(rng.len())),
                );
                want_tasks += 1;
            }
            let mut want_leases = 0;
            for l in 0..rng.next(40) {
                at(
                    &mut view,
                    crate::ca::RESERVED_HUB_ID,
                    hub_lease(format!("{l}/{}", "p".repeat(rng.len()))),
                );
                want_leases += 1;
            }
            for m in 0..rng.next(20) {
                pos += 1;
                say(
                    &mut view,
                    pos,
                    "n0",
                    "a0",
                    &format!("{m}{}", "m".repeat(rng.len().min(16 * 1024))),
                );
            }
            for owner in [true, false] {
                let (snapshot, events) = fitted_snapshot(&view, pos, owner, Some("n0"));
                assert_frames_fit(&snapshot, &events, pos);
                let (tasks, leases) = received(&snapshot, &events);
                assert_eq!(
                    (tasks.len(), leases.len()),
                    (want_tasks, want_leases),
                    "round {round}"
                );
            }
            let scope = Scope::from_view(["n0/p".into()].into(), &view);
            let (snapshot, events) = fitted_snapshot(&scope.filter_view(&view), pos, true, None);
            assert_frames_fit(&snapshot, &events, pos);
        }
    }

    async fn next<S: AsyncRead + AsyncWrite + Unpin>(c: &mut Conn<S>) -> Option<Frame> {
        tokio::time::timeout(Duration::from_millis(500), c.recv())
            .await
            .ok()
            .map(|f| f.unwrap().unwrap())
    }

    /// G020, over a window's connection: a hub whose board holds the audit's shapes still lets a window connect, and the window reads
    /// the snapshot and then every task and lease that did not fit, at the snapshot's position.
    #[tokio::test]
    async fn a_window_connects_to_a_board_too_big_for_one_frame_and_gets_all_of_it() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        for i in 0..70 {
            hub.emit_for_test(
                hub_task(
                    &format!("t-{i:02}"),
                    format!("{i:02}{}", "t".repeat(16 * 1024)),
                ),
                1,
            )
            .unwrap();
        }
        for i in 0..2 {
            hub.emit_for_test(hub_lease(format!("src/{i}{}", "a".repeat(600 * 1024))), 1)
                .unwrap();
        }
        let (client, server) = tokio::io::duplex(64 * 1024);
        let hub = Arc::new(hub);
        let serving = Arc::clone(&hub);
        let window = tokio::spawn(async move {
            let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            serve_client(conn, &serving, first).await
        });
        let mut c = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        c.send(&frame(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        ))
        .await
        .unwrap();
        assert_eq!(next(&mut c).await.unwrap().kind, kinds::WELCOME);
        let f = next(&mut c).await.unwrap();
        assert_eq!(f.kind, kinds::SNAPSHOT);
        let snapshot = v1::Snapshot::decode(f.payload.as_slice()).unwrap();
        let mut events = Vec::new();
        while let Some(f) = next(&mut c).await {
            assert_eq!(f.kind, kinds::POSITIONED_EVENT);
            let p = v1::PositionedEvent::decode(f.payload.as_slice()).unwrap();
            assert_eq!(p.pos, snapshot.pos);
            events.push(p.event.unwrap());
        }
        let (tasks, leases) = received(&snapshot, &events);
        assert_eq!(tasks.len(), 70);
        assert!(tasks.iter().all(|(_, title)| title.len() == 2 + 16 * 1024));
        assert_eq!(leases.len(), 2);
        assert!(leases.iter().all(|path| path.len() == 5 + 600 * 1024));
        window.abort();
    }

    /// t-606: the pending sign-ins reach the owner's snapshot only, never a member's or a non-owner's.
    #[test]
    fn pending_sign_ins_are_in_the_owners_snapshot_only() {
        let mut view = fixture("agora");
        view.sign_ins.insert(
            "n1/agent-7".into(),
            v1::AgentSignInRequired {
                agent_id: "agent-7".into(),
                project_id: "p".into(),
                ..Default::default()
            },
        );
        let owner = snapshot_of(&view, SNAPSHOT_POS);
        assert_eq!(owner.sign_ins.len(), 1);
        assert!(
            owner.sign_ins[0].terminal_id.is_empty(),
            "no sign-in terminal runs"
        );
        assert_eq!(owner.sign_ins[0].node_id, "n1");
        assert_eq!(
            owner.sign_ins[0]
                .required
                .as_ref()
                .map(|r| r.agent_id.as_str()),
            Some("agent-7")
        );
        assert!(snapshot_for_client(&view, SNAPSHOT_POS, false)
            .sign_ins
            .is_empty());
        let scope = Scope::from_view(["n1/p".into()].into(), &view);
        assert!(snapshot_of(&scope.filter_view(&view), SNAPSHOT_POS)
            .sign_ins
            .is_empty());
        // t-606 step B: its terminal sign-in runs: the owner's snapshot names the terminal; a member gets neither.
        view.apply(&v1::Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 1,
            body: Some(Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: "t-signin-agent-7".into(),
                node_id: "n1".into(),
                purpose: v1::TerminalPurpose::Service.into(),
                agent_id: String::new(),
            })),
        });
        assert_eq!(
            snapshot_of(&view, SNAPSHOT_POS).sign_ins[0].terminal_id,
            "t-signin-agent-7"
        );
        let scope = Scope::from_view(["n1/p".into()].into(), &view);
        let member = snapshot_of(&scope.filter_view(&view), SNAPSHOT_POS);
        assert!(member.sign_ins.is_empty());
        assert!(!member
            .terminals
            .iter()
            .any(|t| t.terminal_id.contains("signin")));
    }

    /// ADR-0134 decision 4 (M3.10): which of the owner's accounts an agent runs under is in the owner's full snapshot only; a viewer's
    /// (any non-owner) and a member's or scoped window's get it empty, and the hub keeps only a well-formed id.
    #[test]
    fn an_agents_account_is_in_the_owners_snapshot_only() {
        let mut view = View::default();
        for (pos, agent, account) in [
            (1, "a1", "acct-0123456789abcdef"),
            (2, "a2", "acct-0123456789ABCDEF"),
            (3, "a3", "../../etc"),
        ] {
            record(
                &mut view,
                pos,
                "n1",
                Body::AgentStarted(v1::AgentStarted {
                    node_id: "n1".into(),
                    agent_id: agent.into(),
                    project_id: "p".into(),
                    account_id: account.into(),
                    ..Default::default()
                }),
            );
        }
        let account_of = |snap: &v1::Snapshot, agent: &str| {
            snap.agents
                .iter()
                .find(|a| a.agent_id.ends_with(agent))
                .map(|a| a.account_id.clone())
                .unwrap_or_else(|| panic!("{agent} is not in the snapshot"))
        };
        let owner = snapshot_of(&view, SNAPSHOT_POS);
        assert_eq!(account_of(&owner, "a1"), "acct-0123456789abcdef");
        assert_eq!(account_of(&owner, "a2"), "", "not an id the node gives");
        assert_eq!(account_of(&owner, "a3"), "");
        let viewer = snapshot_for_client(&view, SNAPSHOT_POS, false);
        assert_eq!(account_of(&viewer, "a1"), "");
        let scope = Scope::from_view(["n1/p".into()].into(), &view);
        let member = snapshot_of(&scope.filter_view(&view), SNAPSHOT_POS);
        assert_eq!(account_of(&member, "a1"), "");
        // The event itself: kept for the owner's full window, emptied for everyone else.
        let started = v1::Event {
            producer_id: "n1".into(),
            body: Some(Body::AgentStarted(v1::AgentStarted {
                agent_id: "a4".into(),
                account_id: "acct-0123456789abcdef".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        assert!(crate::scope::redact_account(&started, true).is_none());
        let Some(Body::AgentStarted(shown)) =
            crate::scope::redact_account(&started, false).and_then(|e| e.body)
        else {
            panic!("an account was sent to a window that is not the owner's");
        };
        assert_eq!(shown.account_id, "");
        assert_eq!(shown.agent_id, "a4");
    }

    /// ADR-0147 Amendment A point 3: an agent's unread count is in every snapshot that holds the agent (the owner's, a viewer's, a
    /// member's of its project), and a member of another project gets neither the agent nor its count.
    #[test]
    fn an_agents_unread_count_is_in_every_snapshot_that_holds_it() {
        let mut view = View::default();
        record(
            &mut view,
            1,
            "n1",
            Body::AgentStarted(v1::AgentStarted {
                node_id: "n1".into(),
                agent_id: "a1".into(),
                project_id: "p".into(),
                ..Default::default()
            }),
        );
        record(
            &mut view,
            2,
            "n1",
            Body::AgentUnreadChanged(v1::AgentUnreadChanged {
                agent_id: "a1".into(),
                count: 3,
                oldest_at_ms: 1_700,
                wake_outcome: v1::UnreadWakeOutcome::Started as i32,
                wake_turn: v1::UnreadWakeTurn::Started as i32,
                ..Default::default()
            }),
        );
        let said = Some((
            3,
            1_700,
            v1::UnreadWakeOutcome::Started,
            v1::UnreadWakeTurn::Started,
        ));
        let unread_of = |snap: &v1::Snapshot| {
            snap.agents
                .iter()
                .find(|a| a.agent_id.ends_with("a1"))
                .map(|a| {
                    (
                        a.unread_messages,
                        a.unread_since_ms,
                        a.unread_wake_outcome(),
                        a.unread_wake_turn(),
                    )
                })
        };
        assert_eq!(unread_of(&snapshot_of(&view, SNAPSHOT_POS)), said);
        assert_eq!(
            unread_of(&snapshot_for_client(&view, SNAPSHOT_POS, false)),
            said
        );
        let member = Scope::from_view(["n1/p".into()].into(), &view);
        assert_eq!(
            unread_of(&snapshot_of(&member.filter_view(&view), SNAPSHOT_POS)),
            said
        );
        let other = Scope::from_view(["n1/q".into()].into(), &view);
        assert_eq!(
            unread_of(&snapshot_of(&other.filter_view(&view), SNAPSHOT_POS)),
            None
        );
    }

    /// The Office state-time supplement: an agent's state time (62) and a request's time (10) are in every snapshot that holds the
    /// agent or the request, so a window that reloads still says how long each has waited.
    #[test]
    fn the_state_and_request_times_are_in_every_snapshot_that_holds_them() {
        let mut view = View::default();
        let at = |view: &mut View, pos: u64, at_ms: u64, body: Body| {
            view.apply_at(
                pos,
                &v1::Event {
                    producer_id: "n1".into(),
                    at_ms,
                    body: Some(body),
                    ..Default::default()
                },
            );
        };
        at(
            &mut view,
            1,
            1_000,
            Body::AgentStarted(v1::AgentStarted {
                node_id: "n1".into(),
                agent_id: "a1".into(),
                project_id: "p".into(),
                ..Default::default()
            }),
        );
        at(
            &mut view,
            2,
            2_000,
            Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: "a1".into(),
                state: v1::AgentState::Blocked as i32,
                reported: true,
            }),
        );
        at(
            &mut view,
            3,
            2_500,
            Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "r1".into(),
                agent_id: "a1".into(),
                action: "run".into(),
                ..Default::default()
            }),
        );
        let times = |snap: &v1::Snapshot| {
            (
                snap.agents
                    .iter()
                    .find(|a| a.agent_id.ends_with("a1"))
                    .map(|a| a.state_since_ms),
                snap.approvals
                    .iter()
                    .find(|r| r.approval_id.ends_with("r1"))
                    .map(|r| r.requested_at_ms),
            )
        };
        let both = (Some(2_000), Some(2_500));
        assert_eq!(times(&snapshot_of(&view, SNAPSHOT_POS)), both);
        assert_eq!(
            times(&snapshot_for_client(&view, SNAPSHOT_POS, false)),
            both
        );
        let member = Scope::from_view(["n1/p".into()].into(), &view);
        assert_eq!(
            times(&snapshot_of(&member.filter_view(&view), SNAPSHOT_POS)),
            both
        );
        let other = Scope::from_view(["n1/q".into()].into(), &view);
        assert_eq!(
            times(&snapshot_of(&other.filter_view(&view), SNAPSHOT_POS)),
            (None, None)
        );
    }

    /// ADR-0155 (slice 1 supplement, fields 40 and 61): an agent's first run, as its node's ledger proves it, is in the unscoped owner's
    /// snapshot only (the identity the owner names in a team command); a viewer's and a member's or scoped window's get it empty, a
    /// value that is not 16 bytes is not kept, and a restart's `AgentStarted` carrying the same first run keeps it.
    #[test]
    fn an_agents_first_run_is_in_the_owners_snapshot_only() {
        let mut view = View::default();
        for (pos, agent, first) in [
            (1, "a1", vec![3; 16]),
            (2, "a2", vec![3; 15]),
            (3, "a3", Vec::new()),
        ] {
            record(
                &mut view,
                pos,
                "n1",
                Body::AgentStarted(v1::AgentStarted {
                    node_id: "n1".into(),
                    agent_id: agent.into(),
                    project_id: "p".into(),
                    first_run_id: first,
                    run_id: vec![pos as u8; 16],
                    ..Default::default()
                }),
            );
        }
        record(
            &mut view,
            4,
            "n1",
            Body::AgentStarted(v1::AgentStarted {
                node_id: "n1".into(),
                agent_id: "a1".into(),
                project_id: "p".into(),
                first_run_id: vec![3; 16],
                run_id: vec![9; 16],
                ..Default::default()
            }),
        );
        let first_of = |snap: &v1::Snapshot, agent: &str| {
            snap.agents
                .iter()
                .find(|a| a.agent_id.ends_with(agent))
                .map(|a| a.first_run_id.clone())
                .unwrap_or_else(|| panic!("{agent} is not in the snapshot"))
        };
        let owner = snapshot_of(&view, SNAPSHOT_POS);
        assert_eq!(first_of(&owner, "a1"), vec![3; 16]);
        assert_eq!(first_of(&owner, "a2"), Vec::<u8>::new(), "not a run id");
        assert_eq!(first_of(&owner, "a3"), Vec::<u8>::new());
        let viewer = snapshot_for_client(&view, SNAPSHOT_POS, false);
        assert_eq!(first_of(&viewer, "a1"), Vec::<u8>::new());
        let scope = Scope::from_view(["n1/p".into()].into(), &view);
        let member = snapshot_of(&scope.filter_view(&view), SNAPSHOT_POS);
        assert_eq!(first_of(&member, "a1"), Vec::<u8>::new());
    }

    /// ADR-0155 (t-2125 slice 2b-2b): a node-local board's team is in the snapshot of every window that may see that board, and each
    /// agent's role in it: matched on its first run in the owner's snapshot, on the live run bound to the role in a scoped one (which
    /// holds no first run); a member of another project gets neither.
    #[test]
    fn a_boards_team_and_each_agents_role_are_in_the_snapshots_that_see_the_board() {
        let mut view = View::default();
        for (pos, agent, first, run) in [(1, "a", 1u8, 7u8), (2, "b", 2, 8)] {
            record(
                &mut view,
                pos,
                "n1",
                Body::AgentStarted(v1::AgentStarted {
                    node_id: "n1".into(),
                    agent_id: agent.into(),
                    project_id: "p".into(),
                    first_run_id: vec![first; 16],
                    run_id: vec![run; 16],
                    ..Default::default()
                }),
            );
        }
        let member = |agent: &str, first: u8, role: v1::TeamRole, bound: &[u8]| v1::TeamMember {
            agent: Some(v1::TeamAgentIdentity {
                node_id: "n1".into(),
                agent_id: agent.into(),
                first_run_id: vec![first; 16],
            }),
            role: role as i32,
            bound_run_id: bound.to_vec(),
        };
        record(
            &mut view,
            3,
            "n1",
            Body::TeamChanged(v1::TeamChanged {
                project_id: "p".into(),
                local_board_node_id: "n1".into(),
                team_version: 4,
                upserted: vec![
                    member("a", 1, v1::TeamRole::Leader, &[7; 16]),
                    member("b", 2, v1::TeamRole::Reviewer, &[]),
                ],
                full: true,
                ..Default::default()
            }),
        );
        let roles = |snap: &v1::Snapshot| {
            let mut r: Vec<(String, i32)> = snap
                .agents
                .iter()
                .map(|a| (a.agent_id.clone(), a.team_role))
                .collect();
            r.sort();
            r
        };
        let owner = snapshot_of(&view, SNAPSHOT_POS);
        assert_eq!(owner.team.len(), 1);
        assert_eq!(
            (
                owner.team[0].project_id.as_str(),
                owner.team[0].local_board_node_id.as_str(),
                owner.team[0].team_version
            ),
            ("p", "n1", 4)
        );
        assert_eq!(owner.team[0].members.len(), 2);
        assert_eq!(
            roles(&owner),
            [
                ("n1/a".to_string(), v1::TeamRole::Leader as i32),
                ("n1/b".to_string(), v1::TeamRole::Reviewer as i32)
            ]
        );
        let scope = Scope::from_view(["n1/p".into()].into(), &view);
        let scoped = snapshot_of(&scope.filter_view(&view), SNAPSHOT_POS);
        assert_eq!(scoped.team.len(), 1);
        assert_eq!(
            roles(&scoped),
            [
                ("n1/a".to_string(), v1::TeamRole::Leader as i32),
                ("n1/b".to_string(), v1::TeamRole::Unspecified as i32)
            ],
            "without a first run only a bound live run names a member"
        );
        let other = Scope::from_view(["n1/q".into()].into(), &view);
        assert!(snapshot_of(&other.filter_view(&view), SNAPSHOT_POS)
            .team
            .is_empty());
    }

    /// t-2128 S7a: the team's grant in force is in the owner's full window's snapshot only: never a viewer's, nor a scoped window's
    /// (whose snapshot is made as an owner's, from its cut).
    #[test]
    fn a_teams_grant_is_in_the_owners_full_snapshot_only() {
        let mut view = View::default();
        let leader = v1::TeamAgentIdentity {
            node_id: "n1".into(),
            agent_id: "a".into(),
            first_run_id: vec![1; 16],
        };
        record(
            &mut view,
            1,
            "n1",
            Body::TeamChanged(v1::TeamChanged {
                project_id: "p".into(),
                local_board_node_id: "n1".into(),
                team_version: 2,
                upserted: vec![v1::TeamMember {
                    agent: Some(leader.clone()),
                    role: v1::TeamRole::Leader as i32,
                    bound_run_id: vec![7; 16],
                }],
                full: true,
                grant: Some(Box::new(v1::TeamGrant {
                    project_id: "p".into(),
                    leader: Some(leader),
                    bound_run_id: vec![7; 16],
                    team_version: 2,
                    actions: vec!["give".into()],
                    signature: vec![9; 64],
                    ..Default::default()
                })),
                ..Default::default()
            }),
        );
        let grant = |snap: &v1::Snapshot| {
            assert_eq!(snap.team.len(), 1);
            snap.team[0].grant.as_ref().map(|g| g.signature.clone())
        };
        assert_eq!(grant(&snapshot_of(&view, SNAPSHOT_POS)), Some(vec![9; 64]));
        assert_eq!(
            grant(&snapshot_for_client(&view, SNAPSHOT_POS, false)),
            None
        );
        let scope = Scope::from_view(["n1/p".into()].into(), &view);
        let cut = scope.filter_view(&view);
        assert_eq!(grant(&snapshot_of(&cut, SNAPSHOT_POS)), None);
        // The view itself keeps it: the cut is a copy.
        assert!(view.teams.values().all(|t| t.grant.is_some()));
    }

    /// ADR-0041 Amendment C (t-3922), the snapshot path: every snapshot that shows the machine has its last typing report; its reason
    /// is in the owner's full one only, never a member's or viewer's, nor a scoped window's (made as an owner's, from its cut).
    #[test]
    fn a_typing_reports_reason_is_in_the_owners_full_snapshot_only() {
        let mut view = View::default();
        record(
            &mut view,
            1,
            "n1",
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        );
        record(
            &mut view,
            2,
            "n1",
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c1".into(),
                node_id: "n1".into(),
                project_id: "p".into(),
                path: "/home/eda/p".into(),
            }),
        );
        record(
            &mut view,
            3,
            "n1",
            Body::NodeTyping(v1::NodeTyping {
                mode: v1::NodeTypingMode::Unread as i32,
                reason: "policy.unreadable".into(),
            }),
        );
        let typing = |snap: v1::Snapshot| {
            snap.nodes
                .into_iter()
                .find(|n| n.node_id == "n1")
                .and_then(|n| n.typing)
                .map(|t| (t.mode(), t.reason))
        };
        let unread = v1::NodeTypingMode::Unread;
        assert_eq!(
            typing(snapshot_of(&view, SNAPSHOT_POS)),
            Some((unread, "policy.unreadable".to_string())),
            "the owner's full window"
        );
        assert_eq!(
            typing(snapshot_for_client(&view, SNAPSHOT_POS, false)),
            Some((unread, String::new())),
            "a member or viewer"
        );
        let cut = Scope::from_view(["n1/p".into()].into(), &view).filter_view(&view);
        assert_eq!(
            typing(snapshot_of(&cut, SNAPSHOT_POS)),
            Some((unread, String::new())),
            "a scoped window"
        );
        // The view itself keeps it: the cut is a copy.
        assert_eq!(
            view.nodes["n1"].typing.as_ref().map(|t| t.reason.as_str()),
            Some("policy.unreadable")
        );
    }

    #[test]
    fn ledger_identity_reaches_only_the_owners_full_window() {
        let started = v1::Event {
            body: Some(Body::AgentStarted(v1::AgentStarted {
                first_run_id: vec![3; 16],
                run_id: vec![7; 16],
                account_id: "acct-0123456789abcdef".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        // t-2980: the owner's full window gets the start as the node stated it, so it can choose a new agent or give a role to a
        // resumed run without a fresh snapshot.
        assert!(crate::scope::redact_account(&started, true).is_none());
        let Some(Body::AgentStarted(shown)) =
            crate::scope::redact_account(&started, false).and_then(|event| event.body)
        else {
            panic!("ledger identity was sent to a window that is not the owner's full one");
        };
        assert!(shown.first_run_id.is_empty());
        assert!(shown.account_id.is_empty());
        assert_eq!(shown.run_id, vec![7; 16]);
        // An identity alone, with no account, is still taken out for everyone else.
        let bare = v1::Event {
            body: Some(Body::AgentStarted(v1::AgentStarted {
                first_run_id: vec![3; 16],
                ..Default::default()
            })),
            ..Default::default()
        };
        let Some(Body::AgentStarted(shown)) =
            crate::scope::redact_account(&bare, false).and_then(|event| event.body)
        else {
            panic!("a bare ledger identity was sent to a window that is not the owner's full one");
        };
        assert!(shown.first_run_id.is_empty());
        // t-5916: so is the run that asked for a start, alone; the owner's full window gets it as stated.
        let asked = v1::Event {
            body: Some(Body::AgentStarted(v1::AgentStarted {
                parent_agent_id: "agent-3".into(),
                parent_run_id: vec![5; 16],
                ..Default::default()
            })),
            ..Default::default()
        };
        assert!(crate::scope::redact_account(&asked, true).is_none());
        let Some(Body::AgentStarted(shown)) =
            crate::scope::redact_account(&asked, false).and_then(|event| event.body)
        else {
            panic!("the run that asked was sent to a window that is not the owner's full one");
        };
        assert!(shown.parent_run_id.is_empty());
        assert_eq!(shown.parent_agent_id, "agent-3");
    }

    #[test]
    fn the_shortened_binary_path_frees_budget_for_a_non_owner() {
        let mut view = fixture("/opt/a-machine-specific-installation-directory/agora");
        let message = say(&mut view, 128, "n1", "sender", &"hello ".repeat(40));
        let non_owner = |view: &View| snapshot_for_client(view, SNAPSHOT_POS, false);
        leave_space(&mut view, wire_size(&message), non_owner);

        let result = non_owner(&view);
        assert_eq!(result.encoded_len(), DEFAULT_MAX_PAYLOAD);
        assert_eq!(result.nodes[0].binary, "agora");
        assert_eq!(result.recent_messages, [message]);
        let owner = snapshot_of(&view, SNAPSHOT_POS);
        assert!(owner.encoded_len() <= DEFAULT_MAX_PAYLOAD);
        assert!(owner.recent_messages.is_empty());
    }

    /// ADR-0019 Amendment A decision 9: the mark of the hub's own machine counts in the frame budget (review of f7f1727f7): an owner's
    /// snapshot that fills its frame exactly without it still fits with it, and gives up the message that no longer fits.
    #[test]
    fn the_hub_local_mark_counts_in_the_snapshot_budget() {
        let mut view = fixture("");
        let message = say(&mut view, 128, "n1", "sender", &"hello ".repeat(40));
        let unmarked = |view: &View| snapshot_for_client_marked(view, SNAPSHOT_POS, true, None);
        leave_space(&mut view, wire_size(&message), unmarked);
        assert_eq!(unmarked(&view).encoded_len(), DEFAULT_MAX_PAYLOAD);

        let marked = snapshot_for_client_marked(&view, SNAPSHOT_POS, true, Some("n1"));
        assert!(marked.encoded_len() <= DEFAULT_MAX_PAYLOAD);
        assert!(marked
            .nodes
            .iter()
            .any(|n| n.node_id == "n1" && n.hub_local));
        assert!(marked.recent_messages.is_empty());
        // Only the owner's snapshot carries it.
        let other = snapshot_for_client_marked(&view, SNAPSHOT_POS, false, Some("n1"));
        assert!(other.nodes.iter().all(|n| !n.hub_local));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod event_writer_tests {
    use super::*;
    use crate::store::EventStore;
    use tokio::io::DuplexStream;
    use tokio::sync::oneshot;

    fn support() -> Support {
        Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        }
    }

    fn hello() -> v1::Hello {
        v1::Hello {
            role: v1::Role::Node as i32,
            protocol_generations: vec![1],
            ..Default::default()
        }
    }

    fn online(node: &str, seq: u64) -> Vec<u8> {
        v1::Event {
            producer_id: node.into(),
            seq,
            at_ms: 1,
            body: Some(v1::event::Body::NodeOnline(v1::NodeOnline {
                node_id: node.into(),
                ..Default::default()
            })),
        }
        .encode_to_vec()
    }

    async fn recv(node: &mut Conn<DuplexStream>) -> Frame {
        tokio::time::timeout(Duration::from_secs(2), node.recv())
            .await
            .expect("node reply")
            .unwrap()
            .expect("open node link")
    }

    async fn ping(node: &mut Conn<DuplexStream>) {
        let payload = b"ping".to_vec();
        node.send(&frame(STREAM_CONTROL, kinds::PING, payload.clone()))
            .await
            .unwrap();
        let reply = recv(node).await;
        assert_eq!((reply.stream_id, reply.kind), (STREAM_CONTROL, kinds::PONG));
        assert_eq!(reply.payload, payload);
    }

    // Drain the welcome and snapshot before arming the store hold. The second connection uses
    // the test owner so its heartbeat needs no database access of its own.
    async fn window_ping(window: &mut Conn<DuplexStream>) {
        window
            .send(&frame(STREAM_CONTROL, kinds::PING, vec![7]))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let f = window.recv().await.unwrap().unwrap();
                if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PONG) {
                    assert_eq!(f.payload, [7]);
                    break;
                }
            }
        })
        .await
        .expect("window heartbeat");
    }

    async fn end_window_fixture(hub: Arc<Hub>, dir: &std::path::Path) {
        let mut remaining = hub.shared_store();
        drop(hub);
        // A command writer can outlive its canceled connection. Take the store only after
        // every hub/writer owner has released it, then close its connection before removing files.
        let store = tokio::time::timeout(Duration::from_secs(30), async move {
            loop {
                match Arc::try_unwrap(remaining) {
                    Ok(store) => break store,
                    Err(shared) => remaining = shared,
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("the window fixture's hub and writers released the store");
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_window_waiting_for_access_leaves_another_heartbeat_live_and_observes_revocation() {
        window_during_access(true, false).await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_valid_command_waiting_for_access_is_routed_once() {
        window_during_access(false, false).await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_cancelled_window_wait_makes_no_late_access_decision_or_dispatch() {
        window_during_access(false, true).await;
    }

    async fn window_during_access(revoke_session: bool, cancel_wait: bool) {
        use crate::enroll::Lockout;
        use crate::signin::SignIn;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc;

        let dir = std::env::temp_dir().join(format!(
            "agora-window-check-{}-{}-{revoke_session}-{cancel_wait}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("hub.db");
        let hub = Arc::new(Hub::open(SqliteStore::open(&path).unwrap()).unwrap());
        let other = SqliteStore::open(&path).unwrap();
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let token = signin
            .redeem(&signin.create_code(now_ms()).unwrap(), now_ms())
            .unwrap();
        drop(signin);
        let support = support();
        let mut session = crate::session::NodeSession::new(hub.store(), "sender", &support);
        session.hello(&hello(), 0).unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        hub.ingest(&mut session, &online("sender", 1)).unwrap();
        drop(session);
        let (_registration, mut routed) = hub.router().register("sender");
        let subscribe = || {
            frame(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            )
        };

        let armed = Arc::new(AtomicBool::new(false));
        let entered = Arc::new(tokio::sync::Notify::new());
        let (client, server) = tokio::io::duplex(64 * 1024);
        let checked = tokio::spawn({
            let hub = Arc::clone(&hub);
            let armed = Arc::clone(&armed);
            let entered = Arc::clone(&entered);
            async move {
                let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                let auth = SignIn::new(hub.store(), Arc::new(Lockout::new()));
                let role = || auth.access(&token, now_ms());
                let ready = || {
                    if armed.swap(false, Ordering::SeqCst) {
                        entered.notify_one();
                    }
                    auth.access_if_ready(&token, now_ms())
                };
                serve_client_while(conn, &hub, subscribe(), &role, Some(&ready), &|| true, None)
                    .await
            }
        });
        let mut first = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let (client, server) = tokio::io::duplex(64 * 1024);
        let independent = tokio::spawn({
            let hub = Arc::clone(&hub);
            async move {
                let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                serve_client(conn, &hub, subscribe()).await
            }
        });
        let mut second = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        window_ping(&mut second).await;
        window_ping(&mut first).await;

        // A runtime timer cannot free a blocked single worker. This thread always releases the
        // mutex, even on the failing build, and commits the sign-out through another handle first.
        let (locked, ready) = oneshot::channel();
        let (pong, seen) = mpsc::channel();
        let holder = std::thread::spawn({
            let hub = Arc::clone(&hub);
            move || {
                let guard = hub.store().lock().unwrap();
                locked.send(()).unwrap();
                let before_release = seen.recv_timeout(Duration::from_secs(2)).is_ok();
                if revoke_session {
                    let revoke = SignIn::new(&other, Arc::new(Lockout::new()));
                    assert_eq!(revoke.revoke_all().unwrap(), 1);
                }
                drop(guard);
                before_release
            }
        });
        ready.await.unwrap();
        armed.store(true, Ordering::SeqCst);
        let input = v1::CommandRequest {
            request_id: "key".into(),
            target_node: "sender".into(),
            command: Some(command_request::Command::TerminalInput(v1::TerminalInput {
                terminal_id: "t".into(),
                data: vec![b'x'],
            })),
            ..Default::default()
        };
        first
            .send(&frame(STREAM_COMMANDS, 0, input.encode_to_vec()))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .expect("session check started");
        window_ping(&mut second).await;
        if cancel_wait {
            checked.abort();
            let _ = checked.await;
            let _ = pong.send(());
            let before_release = holder.join().unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(matches!(
                routed.try_recv(),
                Err(tokio::sync::mpsc::error::TryRecvError::Empty)
            ));
            assert!(before_release);
            first.close().await;
            second.close().await;
            let _ = independent.await.unwrap();
            end_window_fixture(hub, &dir).await;
            return;
        }
        let _ = pong.send(());
        let before_release = holder.join().unwrap();
        if revoke_session {
            let result = tokio::time::timeout(Duration::from_secs(5), checked)
                .await
                .expect("revocation ends the connection")
                .unwrap();
            assert!(matches!(result, Err(ServeError::Refused)));
            assert!(matches!(
                routed.try_recv(),
                Err(tokio::sync::mpsc::error::TryRecvError::Empty)
            ));
            let after = tokio::time::timeout(Duration::from_secs(2), first.recv())
                .await
                .expect("refused window closed");
            assert!(
                !matches!(after, Ok(Some(_))),
                "no window data after refusal"
            );
        } else {
            let _one = tokio::time::timeout(Duration::from_secs(5), routed.recv())
                .await
                .expect("the valid command is routed")
                .expect("router is open");
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(matches!(
                routed.try_recv(),
                Err(tokio::sync::mpsc::error::TryRecvError::Empty)
            ));
            first.close().await;
            checked.abort();
            let _ = checked.await;
        }
        second.close().await;
        let _ = independent.await.unwrap();
        assert!(
            before_release,
            "another window must receive its pong while the store is held"
        );
        end_window_fixture(hub, &dir).await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn an_expiry_while_the_store_is_busy_refuses_the_waiting_window() {
        use crate::enroll::Lockout;
        use crate::signin::{SignIn, SESSION_TTL_MS};
        use std::sync::atomic::{AtomicU64, Ordering};

        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let signin = SignIn::new(&store, Arc::new(Lockout::new()));
        let token = signin.start_session(0).unwrap();
        let now = Arc::new(AtomicU64::new(1));
        let (locked, ready) = oneshot::channel();
        let (release, done) = std::sync::mpsc::channel();
        let holding = {
            let store = Arc::clone(&store);
            std::thread::spawn(move || {
                let guard = store.lock().unwrap();
                locked.send(()).unwrap();
                done.recv().unwrap();
                drop(guard);
            })
        };
        ready.await.unwrap();
        let clock = Arc::clone(&now);
        let expires = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            clock.store(SESSION_TTL_MS, Ordering::SeqCst);
            let _ = release.send(());
        });
        let role = || signin.access(&token, now.load(Ordering::SeqCst));
        let probe = || signin.access_if_ready(&token, now.load(Ordering::SeqCst));
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            access_when_ready(
                &role,
                Some(&probe),
                Duration::from_secs(1),
                &|| true,
                store.access_turn(),
            ),
        )
        .await
        .expect("bounded access check");
        expires.await.unwrap();
        holding.join().unwrap();
        assert!(result.is_none());
        assert!(
            signin.access(&token, 1).is_none(),
            "expired session remains ended after clock rollback"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_lost_lease_refuses_an_access_wait_before_the_store_is_free() {
        use crate::enroll::Lockout;
        use crate::signin::SignIn;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let token = signin.start_session(0).unwrap();
        let (locked, ready) = oneshot::channel();
        let (release, done) = std::sync::mpsc::channel();
        let holding = {
            let hub = Arc::clone(&hub);
            std::thread::spawn(move || {
                let guard = hub.store().lock().unwrap();
                locked.send(()).unwrap();
                done.recv().unwrap();
                drop(guard);
            })
        };
        ready.await.unwrap();
        let gate = Arc::clone(&hub);
        let lapse = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            gate.lease_gate().set(true, false);
        });
        let role = || signin.access(&token, 1);
        let probe = || signin.access_if_ready(&token, 1);
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            access_when_ready(
                &role,
                Some(&probe),
                Duration::from_secs(2),
                &|| !hub.lease_lapsed(),
                hub.store().access_turn(),
            ),
        )
        .await
        .expect("lease loss ends the wait");
        assert!(result.is_none());
        lapse.await.unwrap();
        let _ = release.send(());
        holding.join().unwrap();
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "measurement"]
    async fn window_command_latency_without_a_store_wait() {
        for round in 0..6 {
            let old = route_latencies(false, None).await;
            let new = route_latencies(true, None).await;
            for (name, mut samples) in [("old", old), ("ready", new)] {
                samples.sort_unstable();
                println!(
                    "round={round} {name} command route n={} p50={} us p95={} us max={} us",
                    samples.len(),
                    samples[samples.len() / 2],
                    samples[samples.len() * 95 / 100],
                    samples[samples.len() - 1]
                );
            }
        }
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "measurement"]
    async fn window_command_latency_with_store_contention() {
        for (scenario, hold, period) in [("5/10", 5, 10), ("20/25", 20, 25), ("100-once", 100, 0)] {
            for round in 0..3 {
                for (name, ready) in [("old", false), ("ready", true)] {
                    let mut samples = route_latencies(ready, Some((hold, period))).await;
                    samples.sort_unstable();
                    println!("scenario={scenario} round={round} {name} route n={} p50={} us p95={} us max={} us",
                        samples.len(), samples[samples.len()/2], samples[samples.len()*95/100], samples[samples.len()-1]);
                }
            }
        }
    }

    async fn route_latencies(ready_path: bool, hold: Option<(u64, u64)>) -> Vec<u128> {
        use crate::enroll::Lockout;
        use crate::signin::SignIn;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let token = signin.start_session(now_ms()).unwrap();
        drop(signin);
        let support = support();
        let mut session = crate::session::NodeSession::new(hub.store(), "sender", &support);
        session.hello(&hello(), 0).unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        hub.ingest(&mut session, &online("sender", 1)).unwrap();
        drop(session);
        let (_registration, mut routed) = hub.router().register("sender");
        let subscribe = || {
            frame(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            )
        };
        let (client, server) = tokio::io::duplex(64 * 1024);
        let checked = tokio::spawn({
            let hub = Arc::clone(&hub);
            async move {
                let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                let auth = SignIn::new(hub.store(), Arc::new(Lockout::new()));
                let role = || auth.access(&token, now_ms());
                let ready = || auth.access_if_ready(&token, now_ms());
                serve_client_while(
                    conn,
                    &hub,
                    subscribe(),
                    &role,
                    ready_path.then_some(
                        &ready as &(dyn Fn() -> Option<Option<crate::users::Access>> + Sync),
                    ),
                    &|| true,
                    None,
                )
                .await
            }
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        window_ping(&mut window).await;
        let holder = hold.map(|(busy_ms, period_ms)| {
            use std::sync::atomic::{AtomicBool, Ordering};
            let stop = Arc::new(AtomicBool::new(false));
            let thread_stop = Arc::clone(&stop);
            let thread_hub = Arc::clone(&hub);
            let (started, ready) = oneshot::channel();
            let thread = std::thread::spawn(move || {
                let mut started = Some(started);
                loop {
                    let guard = thread_hub.store().lock().unwrap();
                    if let Some(tx) = started.take() {
                        let _ = tx.send(());
                    }
                    std::thread::sleep(Duration::from_millis(busy_ms));
                    drop(guard);
                    if period_ms == 0 || thread_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(period_ms - busy_ms));
                }
            });
            (stop, thread, ready)
        });
        let holder = if let Some((stop, thread, ready)) = holder {
            ready.await.unwrap();
            Some((stop, thread))
        } else {
            None
        };
        let mut samples = Vec::new();
        for i in 0..100 {
            let input = v1::CommandRequest {
                request_id: format!("route-{i}"),
                target_node: "sender".into(),
                command: Some(command_request::Command::TerminalInput(v1::TerminalInput {
                    terminal_id: "t".into(),
                    data: vec![b'x'],
                })),
                ..Default::default()
            };
            let at = std::time::Instant::now();
            window
                .send(&frame(STREAM_COMMANDS, 0, input.encode_to_vec()))
                .await
                .unwrap();
            tokio::time::timeout(Duration::from_secs(5), routed.recv())
                .await
                .unwrap()
                .unwrap();
            samples.push(at.elapsed().as_micros());
        }
        checked.abort();
        let _ = checked.await;
        if let Some((stop, thread)) = holder {
            stop.store(true, std::sync::atomic::Ordering::SeqCst);
            thread.join().unwrap();
        }
        samples
    }

    async fn failed_sent_row(
        disconnect: bool,
        reject_retry: bool,
        node_offline: bool,
    ) -> (Vec<crate::audit::Entry>, u64, u64) {
        use crate::router::ToNode;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let support = support();
        let mut session = crate::session::NodeSession::new(hub.store(), "sender", &support);
        session.hello(&hello(), 0).unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        hub.ingest(&mut session, &online("sender", 1)).unwrap();
        drop(session);
        let (_registration, mut routed) = hub.router().register("sender");
        let predicate = if reject_retry {
            "NEW.action = 'TerminalInput'"
        } else {
            "NEW.action = 'TerminalInput' AND NEW.outcome = 'sent'"
        };
        hub.store()
            .lock()
            .unwrap()
            .execute_batch(&format!(
                "CREATE TEMP TRIGGER fail_sent_once BEFORE INSERT ON main.audit
                 WHEN {predicate} BEGIN SELECT RAISE(FAIL, 'test audit insert failure'); END;"
            ))
            .unwrap();
        let (client, server) = tokio::io::duplex(64 * 1024);
        let serving = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                serve_client(
                    conn,
                    &hub,
                    frame(
                        STREAM_EVENTS,
                        kinds::SUBSCRIBE,
                        v1::Subscribe::default().encode_to_vec(),
                    ),
                )
                .await
            })
        };
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        window_ping(&mut window).await;
        let ask = v1::CommandRequest {
            request_id: "missing-audit".into(),
            target_node: "sender".into(),
            command: Some(command_request::Command::TerminalInput(v1::TerminalInput {
                terminal_id: "terminal".into(),
                data: vec![b'x'],
            })),
            ..Default::default()
        };
        window
            .send(&frame(STREAM_COMMANDS, 0, ask.encode_to_vec()))
            .await
            .unwrap();
        let Some(ToNode::Command { reply, .. }) =
            tokio::time::timeout(Duration::from_secs(5), routed.recv())
                .await
                .unwrap()
        else {
            panic!("the command was not dispatched");
        };
        if !reject_retry {
            hub.store()
                .lock()
                .unwrap()
                .execute_batch("DROP TRIGGER fail_sent_once;")
                .unwrap();
        }
        let mut window = Some(window);
        if disconnect {
            window.take();
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(
                !serving.is_finished(),
                "unanswered settlement still waits for the node"
            );
        }
        if node_offline {
            drop(reply);
        } else {
            reply
                .send(v1::CommandResponse {
                    request_id: "missing-audit".into(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::Empty(v1::Empty {})),
                    })),
                })
                .unwrap();
        }
        if let Some(mut window) = window {
            let answer = tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let f = window.recv().await.unwrap().unwrap();
                    if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                        return v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                    }
                }
            })
            .await
            .unwrap();
            assert!(matches!(
                answer.result,
                Some(command_response::Result::Ok(_))
            ));
            serving.abort();
        } else {
            let _ = tokio::time::timeout(Duration::from_secs(5), serving)
                .await
                .unwrap();
        }
        let rows: Vec<_> = crate::audit::Audit::new(hub.store())
            .list(0, None, 100)
            .unwrap()
            .into_iter()
            .filter(|row| row.action == "TerminalInput")
            .collect();
        (rows, hub.audit_rows_lost(), hub.audit_rows_delayed())
    }

    #[tokio::test]
    async fn a_routed_command_gets_its_audit_row_when_the_sent_insert_fails_once() {
        let (rows, lost, delayed) = failed_sent_row(false, false, false).await;
        assert_eq!(rows.len(), 1, "the routed command must have an audit row");
        assert_eq!(rows[0].outcome, "ok");
        assert_eq!(lost, 0);
        assert_eq!(delayed, 1);
    }

    #[tokio::test]
    async fn a_disconnected_window_still_finishes_the_missing_audit_row() {
        let (rows, lost, delayed) = failed_sent_row(true, false, false).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].outcome, "ok");
        assert_eq!(lost, 0);
        assert_eq!(delayed, 1);
    }

    #[tokio::test]
    async fn a_second_audit_insert_failure_counts_the_missing_row() {
        let (rows, lost, delayed) = failed_sent_row(false, true, false).await;
        assert!(rows.is_empty());
        assert_eq!(lost, 1);
        assert_eq!(delayed, 1);
    }

    #[tokio::test]
    async fn a_missing_sent_row_is_finished_when_its_window_and_node_leave() {
        let (rows, lost, delayed) = failed_sent_row(true, false, true).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].outcome, "node.offline");
        assert_eq!((lost, delayed), (0, 1));
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "measurement"]
    async fn sixty_four_waiters_share_the_store_with_a_steady_writer() {
        use crate::enroll::Lockout;
        use crate::signin::SignIn;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let token = signin.start_session(now_ms()).unwrap();
        drop(signin);
        let (locked, ready) = oneshot::channel();
        let holder = {
            let hub = Arc::clone(&hub);
            std::thread::spawn(move || {
                let mut first = Some(locked);
                let until = std::time::Instant::now() + Duration::from_secs(1);
                while std::time::Instant::now() < until {
                    let guard = hub.store().lock().unwrap();
                    if let Some(tx) = first.take() {
                        let _ = tx.send(());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    drop(guard);
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
        };
        ready.await.unwrap();
        let mut jobs = tokio::task::JoinSet::new();
        for _ in 0..64 {
            let hub = Arc::clone(&hub);
            let token = token.clone();
            jobs.spawn(async move {
                let auth = SignIn::new(hub.store(), Arc::new(Lockout::new()));
                let role = || auth.access(&token, now_ms());
                let probe = || auth.access_if_ready(&token, now_ms());
                let at = std::time::Instant::now();
                assert!(access_when_ready(
                    &role,
                    Some(&probe),
                    Duration::from_secs(3),
                    &|| true,
                    hub.store().access_turn()
                )
                .await
                .is_some());
                at.elapsed().as_micros()
            });
        }
        let mut waits = Vec::new();
        while let Some(done) = tokio::time::timeout(Duration::from_secs(4), jobs.join_next())
            .await
            .unwrap()
        {
            waits.push(done.unwrap());
        }
        holder.join().unwrap();
        waits.sort_unstable();
        println!(
            "64 waiters with 20/25 writer: p50={} us p95={} us max={} us",
            waits[32], waits[60], waits[63]
        );
        assert_eq!(waits.len(), 64);
        assert!(
            waits[63] < 1_000_000,
            "a waiter survived only after the writer stopped"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "measurement"]
    async fn sixty_four_windows_route_during_a_steady_writer() {
        route_sixty_four_windows(true).await;
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "measurement"]
    async fn sixty_four_windows_route_with_the_previous_wait() {
        route_sixty_four_windows(false).await;
    }

    async fn route_sixty_four_windows(ready_path: bool) {
        use crate::enroll::Lockout;
        use crate::router::ToNode;
        use crate::signin::SignIn;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let token = signin.start_session(now_ms()).unwrap();
        drop(signin);
        let support = support();
        let mut session = crate::session::NodeSession::new(hub.store(), "sender", &support);
        session.hello(&hello(), 0).unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        hub.ingest(&mut session, &online("sender", 1)).unwrap();
        drop(session);
        let (_registration, mut routed) = hub.router().register("sender");
        let mut windows = Vec::new();
        for _ in 0..64 {
            let (client, server) = tokio::io::duplex(64 * 1024);
            let checked = tokio::spawn({
                let hub = Arc::clone(&hub);
                let token = token.clone();
                async move {
                    let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                    let auth = SignIn::new(hub.store(), Arc::new(Lockout::new()));
                    let role = || auth.access(&token, now_ms());
                    let ready = || auth.access_if_ready(&token, now_ms());
                    serve_client_while(
                        conn,
                        &hub,
                        frame(
                            STREAM_EVENTS,
                            kinds::SUBSCRIBE,
                            v1::Subscribe::default().encode_to_vec(),
                        ),
                        &role,
                        ready_path.then_some(
                            &ready as &(dyn Fn() -> Option<Option<crate::users::Access>> + Sync),
                        ),
                        &|| true,
                        None,
                    )
                    .await
                }
            });
            let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
                .await
                .unwrap();
            window_ping(&mut window).await;
            windows.push((checked, window));
        }
        let collector = tokio::spawn(async move {
            let mut arrivals = Vec::new();
            while arrivals.len() < 64 {
                let routed = routed.recv().await.unwrap();
                if let ToNode::Command { request, .. } = routed {
                    if let Some(command_request::Command::TerminalInput(input)) = request.command {
                        arrivals.push((input.data[0] as usize, std::time::Instant::now()));
                    }
                }
            }
            arrivals
        });
        let (locked, ready) = oneshot::channel();
        let holder = {
            let hub = Arc::clone(&hub);
            std::thread::spawn(move || {
                let mut first = Some(locked);
                let until = std::time::Instant::now() + Duration::from_secs(1);
                while std::time::Instant::now() < until {
                    let guard = hub.store().lock().unwrap();
                    if let Some(tx) = first.take() {
                        let _ = tx.send(());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    drop(guard);
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
        };
        ready.await.unwrap();
        let mut sent = Vec::new();
        for (i, (_, window)) in windows.iter_mut().enumerate() {
            let input = v1::CommandRequest {
                request_id: format!("route-{i}"),
                target_node: "sender".into(),
                command: Some(command_request::Command::TerminalInput(v1::TerminalInput {
                    terminal_id: "t".into(),
                    data: vec![i as u8],
                })),
                ..Default::default()
            };
            sent.push(std::time::Instant::now());
            window
                .send(&frame(STREAM_COMMANDS, 0, input.encode_to_vec()))
                .await
                .unwrap();
        }
        let arrivals = tokio::time::timeout(Duration::from_secs(3), collector)
            .await
            .unwrap()
            .unwrap();
        holder.join().unwrap();
        let mut times: Vec<u128> = arrivals
            .into_iter()
            .map(|(i, at)| at.duration_since(sent[i]).as_micros())
            .collect();
        times.sort_unstable();
        println!(
            "64 windows ready={ready_path} with 20/25 writer: p50={} us p95={} us max={} us",
            times[32], times[60], times[63]
        );
        assert_eq!(times.len(), 64);
        assert!(
            times[63] < 1_000_000,
            "a window waited for the writer to stop"
        );
        for (checked, _) in windows {
            checked.abort();
            let _ = checked.await;
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cancelling_the_turn_holder_lets_the_next_window_check_access() {
        use crate::enroll::Lockout;
        use crate::signin::SignIn;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let token = signin.start_session(now_ms()).unwrap();
        drop(signin);
        let (locked, ready) = oneshot::channel();
        let (release, done) = std::sync::mpsc::channel();
        let holding = {
            let hub = Arc::clone(&hub);
            std::thread::spawn(move || {
                let guard = hub.store().lock().unwrap();
                locked.send(()).unwrap();
                done.recv().unwrap();
                drop(guard);
            })
        };
        ready.await.unwrap();
        let spawn_check = |hub: Arc<Hub>, token: String| {
            tokio::spawn(async move {
                let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
                let role = || signin.access(&token, now_ms());
                let probe = || signin.access_if_ready(&token, now_ms());
                access_when_ready(
                    &role,
                    Some(&probe),
                    Duration::from_secs(2),
                    &|| true,
                    hub.store().access_turn(),
                )
                .await
            })
        };
        let first = spawn_check(Arc::clone(&hub), token.clone());
        tokio::time::timeout(Duration::from_secs(1), async {
            while hub.store().access_turn().available_permits() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("first holds the turn");
        let second = spawn_check(Arc::clone(&hub), token);
        first.abort();
        let _ = first.await;
        let _ = release.send(());
        let access = tokio::time::timeout(Duration::from_secs(2), second)
            .await
            .unwrap()
            .unwrap();
        holding.join().unwrap();
        assert!(access.is_some());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn an_opening_access_wait_refuses_at_its_bound() {
        use crate::enroll::Lockout;
        use crate::signin::SignIn;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let token = signin.start_session(now_ms()).unwrap();
        let (locked, ready) = oneshot::channel();
        let (release, done) = std::sync::mpsc::channel();
        let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let holding = {
            let hub = Arc::clone(&hub);
            let released = Arc::clone(&released);
            std::thread::spawn(move || {
                let guard = hub.store().lock().unwrap();
                locked.send(()).unwrap();
                let _ = done.recv_timeout(Duration::from_secs(5));
                released.store(true, std::sync::atomic::Ordering::Release);
                drop(guard);
            })
        };
        ready.await.unwrap();
        let role = || signin.access(&token, now_ms());
        let probe = || signin.access_if_ready(&token, now_ms());
        let answer = tokio::time::timeout(
            Duration::from_secs(10),
            access_when_ready(
                &role,
                Some(&probe),
                Duration::from_millis(30),
                &|| true,
                hub.store().access_turn(),
            ),
        )
        .await
        .expect("access_when_ready must end at its bound while the store is still held");
        assert!(answer.is_none());
        assert!(
            !released.load(std::sync::atomic::Ordering::Acquire) && !holding.is_finished(),
            "the wait ended only after the store lock was released"
        );
        let _ = release.send(());
        holding.join().unwrap();
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "measurement"]
    async fn another_window_heartbeat_during_store_contention() {
        for (scenario, hold, period) in [("20/25", 20, 25), ("500-once", 500, 0)] {
            for (name, ready) in [("old", false), ("queue", true)] {
                let mut times = heartbeat_latencies(ready, hold, period).await;
                times.sort_unstable();
                println!(
                    "scenario={scenario} {name} heartbeat n={} p50={} us p95={} us max={} us",
                    times.len(),
                    times[times.len() / 2],
                    times[times.len() * 95 / 100],
                    times[times.len() - 1]
                );
            }
        }
    }

    async fn heartbeat_latencies(ready_path: bool, hold_ms: u64, period_ms: u64) -> Vec<u128> {
        use crate::enroll::Lockout;
        use crate::signin::SignIn;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let token = signin.start_session(now_ms()).unwrap();
        drop(signin);
        let support = support();
        let mut session = crate::session::NodeSession::new(hub.store(), "sender", &support);
        session.hello(&hello(), 0).unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        hub.ingest(&mut session, &online("sender", 1)).unwrap();
        drop(session);
        let (_registration, _routed) = hub.router().register("sender");
        let subscribe = || {
            frame(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            )
        };
        let (first_client, first_server) = tokio::io::duplex(64 * 1024);
        let first_task = tokio::spawn({
            let hub = Arc::clone(&hub);
            async move {
                let (conn, _) = agora_protocol::ws::accept_with_token(first_server)
                    .await
                    .unwrap();
                let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
                let role = || signin.access(&token, now_ms());
                let ready = || signin.access_if_ready(&token, now_ms());
                serve_client_while(
                    conn,
                    &hub,
                    subscribe(),
                    &role,
                    ready_path.then_some(
                        &ready as &(dyn Fn() -> Option<Option<crate::users::Access>> + Sync),
                    ),
                    &|| true,
                    None,
                )
                .await
            }
        });
        let (second_client, second_server) = tokio::io::duplex(64 * 1024);
        let second_task = tokio::spawn({
            let hub = Arc::clone(&hub);
            async move {
                let (conn, _) = agora_protocol::ws::accept_with_token(second_server)
                    .await
                    .unwrap();
                serve_client(conn, &hub, subscribe()).await
            }
        });
        let (first_ready, first_is_ready) = oneshot::channel();
        let (second_ready, second_is_ready) = oneshot::channel();
        let (first_start, first_go) = std::sync::mpsc::channel();
        let (second_start, second_go) = std::sync::mpsc::channel();
        let (measure, measured) = oneshot::channel();
        let first_client_thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let mut window = agora_protocol::ws::connect(first_client, "ws://localhost/")
                    .await
                    .unwrap();
                window_ping(&mut window).await;
                first_ready.send(()).unwrap();
                first_go.recv().unwrap();
                for i in 0..100 {
                    let input = v1::CommandRequest {
                        request_id: format!("key-{i}"),
                        target_node: "sender".into(),
                        command: Some(command_request::Command::TerminalInput(v1::TerminalInput {
                            terminal_id: "t".into(),
                            data: vec![b'x'],
                        })),
                        ..Default::default()
                    };
                    window
                        .send(&frame(STREAM_COMMANDS, 0, input.encode_to_vec()))
                        .await
                        .unwrap();
                    if i == 0 {
                        second_start.send(()).unwrap();
                    }
                }
            });
        });
        let second_client_thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let mut window = agora_protocol::ws::connect(second_client, "ws://localhost/")
                    .await
                    .unwrap();
                window_ping(&mut window).await;
                second_ready.send(()).unwrap();
                second_go.recv().unwrap();
                let mut times = Vec::new();
                for _ in 0..50 {
                    let at = std::time::Instant::now();
                    window_ping(&mut window).await;
                    times.push(at.elapsed().as_micros());
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                measure.send(times).unwrap();
            });
        });
        first_is_ready.await.unwrap();
        second_is_ready.await.unwrap();
        let (locked, store_ready) = oneshot::channel();
        let holder = {
            let hub = Arc::clone(&hub);
            std::thread::spawn(move || {
                let mut first = Some(locked);
                let until = std::time::Instant::now() + Duration::from_secs(1);
                loop {
                    let guard = hub.store().lock().unwrap();
                    if let Some(tx) = first.take() {
                        let _ = tx.send(());
                    }
                    std::thread::sleep(Duration::from_millis(hold_ms));
                    drop(guard);
                    if period_ms == 0 || std::time::Instant::now() >= until {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(period_ms - hold_ms));
                }
            })
        };
        store_ready.await.unwrap();
        first_start.send(()).unwrap();
        let times = tokio::time::timeout(Duration::from_secs(5), measured)
            .await
            .unwrap()
            .unwrap();
        tokio::task::spawn_blocking(move || holder.join().unwrap())
            .await
            .unwrap();
        tokio::task::spawn_blocking(move || first_client_thread.join().unwrap())
            .await
            .unwrap();
        tokio::task::spawn_blocking(move || second_client_thread.join().unwrap())
            .await
            .unwrap();
        first_task.abort();
        second_task.abort();
        times
    }

    async fn connect(
        hub: &Arc<Hub>,
        node_id: &'static str,
    ) -> (
        Conn<DuplexStream>,
        tokio::task::JoinHandle<Result<(), ServeError>>,
    ) {
        let (mut node, link) = open_link(hub, node_id, &[]).await;
        // This comes after the hub has recorded the link open, which also writes to SQLite.
        ping(&mut node).await;
        (node, link)
    }

    /// A node connection through `Hello` and an empty `Resume` (the node has nothing to send), both sides offering `caps`.
    async fn open_link(
        hub: &Arc<Hub>,
        node_id: &'static str,
        caps: &[&str],
    ) -> (
        Conn<DuplexStream>,
        tokio::task::JoinHandle<Result<(), ServeError>>,
    ) {
        open_valid_link(hub, node_id, caps, || true).await
    }

    async fn open_valid_link(
        hub: &Arc<Hub>,
        node_id: &'static str,
        caps: &[&str],
        valid: impl Fn() -> bool + Sync + Send + 'static,
    ) -> (
        Conn<DuplexStream>,
        tokio::task::JoinHandle<Result<(), ServeError>>,
    ) {
        let caps: Vec<String> = caps.iter().map(|c| (*c).to_string()).collect();
        let (client, server) = tokio::io::duplex(8192);
        let hub = Arc::clone(hub);
        let offered = caps.clone();
        let link = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let support = Support {
                capabilities: offered,
                ..support()
            };
            serve_node_while(conn, node_id, &hub, &support, NODE_SILENCE, Arc::new(valid)).await
        });
        let mut node = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let hello = v1::Hello {
            capabilities: caps,
            ..hello()
        };
        node.send(&frame(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
            .await
            .unwrap();
        assert_eq!(recv(&mut node).await.kind, kinds::WELCOME);
        node.send(&frame(STREAM_CONTROL, kinds::RESUME, Vec::new()))
            .await
            .unwrap();
        assert_eq!(recv(&mut node).await.kind, kinds::RESUME_OK);
        (node, link)
    }

    /// t-13685: whether a standby could take over reaches the owner's full window alone, as an event and in the snapshot; what a link that
    /// did not agree sends is stored blank.
    #[tokio::test]
    async fn a_standbys_readiness_is_for_the_owners_full_window_only() {
        use crate::server::commands::owner_window_only;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let ready = v1::event::Body::StandbyReadyChanged(v1::StandbyReadyChanged {
            state: v1::StandbyReady::No.into(),
            reason: "no_commit".into(),
            checked_at_ms: 9,
        });
        let mut links = Vec::new();
        for (node, caps) in [
            ("old", &[][..]),
            (
                "new",
                &[agora_protocol::handshake::HUB_STANDBY_READY_V1][..],
            ),
        ] {
            let (mut link, task) = open_link(&hub, node, caps).await;
            let event = v1::Event {
                producer_id: node.into(),
                seq: 2,
                at_ms: 2,
                body: Some(ready.clone()),
            };
            let folder = v1::Event {
                producer_id: node.into(),
                seq: 3,
                at_ms: 3,
                body: Some(v1::event::Body::CheckoutDiscovered(
                    v1::CheckoutDiscovered {
                        checkout_id: "c1".into(),
                        node_id: node.into(),
                        project_id: "p".into(),
                        path: "/p".into(),
                    },
                )),
            };
            for payload in [
                online(node, 1),
                event.encode_to_vec(),
                folder.encode_to_vec(),
            ] {
                link.send(&frame(STREAM_EVENTS, kinds::EVENT, payload))
                    .await
                    .unwrap();
            }
            links.push((link, task));
        }
        let stored = |node: &str, seq: u64| {
            let rows = hub.subscribe(Some(0)).unwrap().backlog.all().unwrap();
            rows.into_iter()
                .find(|d| d.event.producer_id == node && d.event.seq == seq)
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            while stored("old", 3).is_none() || stored("new", 3).is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("both rows applied");
        assert!(stored("old", 2).unwrap().event.body.is_none());
        let kept = stored("new", 2).unwrap();
        assert_eq!(kept.event.body.as_ref(), Some(&ready));
        assert!(owner_window_only(&kept.event));
        let view = hub.view().0.clone();
        let of = |snap: v1::Snapshot, node: &str| {
            let n = snap.nodes.into_iter().find(|n| n.node_id == node).unwrap();
            n.standby_ready.map(|s| (s.state(), s.reason))
        };
        let said = Some((v1::StandbyReady::No, "no_commit".to_string()));
        assert_eq!(of(snapshot_for_client(&view, 9, true), "new"), said);
        assert_eq!(of(snapshot_for_client(&view, 9, true), "old"), None);
        assert_eq!(
            of(snapshot_for_client(&view, 9, false), "new"),
            None,
            "a member"
        );
        let cut = crate::scope::Scope::from_view(["new/p".into()].into(), &view).filter_view(&view);
        assert_eq!(
            of(snapshot_for_client(&cut, 9, true), "new"),
            None,
            "a scoped window"
        );
        for (link, task) in links {
            drop(link);
            let _ = task.await;
        }
    }

    /// ADR-0041 Amendment C (t-3922), the event paths: a typing report reaches a window live, from the store on a replay, and as a
    /// node's restatement after a resync (another row on the same link) through `send_shown`, which gives its reason to the owner's
    /// full window only. Only an agreed link's report is kept.
    #[tokio::test]
    async fn a_typing_report_reaches_windows_live_and_replayed_with_its_reason_for_the_owners_full_window_only(
    ) {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let report = |node: &str, seq: u64| {
            v1::Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(v1::event::Body::NodeTyping(v1::NodeTyping {
                    mode: v1::NodeTypingMode::Unread as i32,
                    reason: "policy.unreadable".into(),
                })),
            }
            .encode_to_vec()
        };
        let live = hub.subscribe(None).unwrap();
        let mut links = Vec::new();
        for (node, caps) in [
            ("old", &[][..]),
            ("new", &[agora_protocol::handshake::NODE_TYPING_V1][..]),
        ] {
            let (mut link, task) = open_link(&hub, node, caps).await;
            link.send(&frame(STREAM_EVENTS, kinds::EVENT, online(node, 1)))
                .await
                .unwrap();
            // The report, and the same again as a restatement after a resync.
            for seq in [2, 3] {
                link.send(&frame(STREAM_EVENTS, kinds::EVENT, report(node, seq)))
                    .await
                    .unwrap();
            }
            links.push((link, task));
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            let stored = |node: &str| {
                hub.subscribe(Some(0))
                    .unwrap()
                    .backlog
                    .all()
                    .unwrap()
                    .iter()
                    .any(|d| d.event.producer_id == node && d.event.seq == 3)
            };
            while !stored("old") || !stored("new") {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("both links' rows applied");
        assert!(
            hub.view().0.nodes["old"].typing.is_none(),
            "a link that did not agree is stored blank"
        );
        // What a window is sent of a delivered event, for the owner's full window, an owner's scoped device, and a member.
        async fn shown(
            hub: &Hub,
            d: &crate::hub::Delivered,
            owner: bool,
            full: bool,
        ) -> Option<v1::Event> {
            let (a, b) = tokio::io::duplex(1 << 16);
            let accepted =
                tokio::spawn(
                    async move { agora_protocol::ws::accept_with_token(b).await.unwrap().0 },
                );
            let mut window = agora_protocol::ws::connect(a, "ws://localhost/")
                .await
                .unwrap();
            let mut conn = accepted.await.unwrap();
            crate::server::commands::send_shown(&mut conn, hub, d, owner, full, "u")
                .await
                .unwrap();
            drop(conn);
            let f = tokio::time::timeout(Duration::from_secs(2), window.recv())
                .await
                .expect("a frame")
                .ok()
                .flatten()?;
            v1::PositionedEvent::decode(f.payload.as_slice())
                .unwrap()
                .event
        }
        let reason = |e: Option<v1::Event>| match e.and_then(|e| e.body) {
            Some(v1::event::Body::NodeTyping(t)) => Some((t.mode(), t.reason)),
            _ => None,
        };
        let typed = |d: &crate::hub::Delivered| {
            d.event.producer_id == "new"
                && matches!(d.event.body, Some(v1::event::Body::NodeTyping(_)))
        };
        let mut live_rows = Vec::new();
        while let Ok(d) = live.live.try_recv() {
            if typed(&d) {
                live_rows.push(d);
            }
        }
        let replayed: Vec<_> = hub
            .subscribe(Some(0))
            .unwrap()
            .backlog
            .all()
            .unwrap()
            .into_iter()
            .filter(|d| typed(d))
            .collect();
        assert_eq!(
            (live_rows.len(), replayed.len()),
            (2, 2),
            "the report and its restatement"
        );
        let unread = v1::NodeTypingMode::Unread;
        for d in live_rows.iter().chain(&replayed) {
            assert_eq!(
                reason(shown(&hub, d, true, true).await),
                Some((unread, "policy.unreadable".to_string())),
                "the owner's full window"
            );
            for (owner, who) in [(true, "an owner's scoped device"), (false, "a member")] {
                assert_eq!(
                    reason(shown(&hub, d, owner, false).await),
                    Some((unread, String::new())),
                    "{who}"
                );
            }
        }
        for (link, task) in links {
            drop(link);
            let _ = task.await;
        }
    }

    async fn hold_store(
        hub: &Arc<Hub>,
    ) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
        let (release, held) = std::sync::mpsc::channel();
        let (locked, ready) = oneshot::channel();
        let hub = Arc::clone(hub);
        let holder = std::thread::spawn(move || {
            let _store = hub.store().lock().unwrap();
            locked.send(()).unwrap();
            // A test failure must release the connection mutex.
            let _ = held.recv_timeout(Duration::from_secs(5));
        });
        ready.await.unwrap();
        (release, holder)
    }

    #[tokio::test]
    async fn a_node_waiting_for_sqlite_does_not_delay_either_nodes_ping() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut sender, sending) = connect(&hub, "sender").await;
        let (mut peer, peering) = connect(&hub, "peer").await;
        let (release, holder) = hold_store(&hub).await;

        sender
            .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", 1)))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while hub.event_writer.available_permits() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("event write admitted");

        ping(&mut peer).await;
        // Already admitted, so the second event cannot join the first batch.
        sender
            .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", 2)))
            .await
            .unwrap();
        ping(&mut sender).await;
        // The pong must not be preceded by either acknowledgement.
        assert_eq!(hub.event_writer.available_permits(), 0);
        release.send(()).expect("store still held");
        assert_eq!(ack_of(&mut sender).await, 2);
        holder.join().unwrap();
        sender.close().await;
        peer.close().await;
        sending.await.unwrap().unwrap();
        peering.await.unwrap().unwrap();
    }

    /// t-13529: machines that come back while the hub's disk stalls wait for it in their opening. The open links and the windows go on,
    /// however many they are; once the disk answers, each machine is online.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn machines_that_come_back_while_the_store_waits_do_not_stop_the_open_links() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut open, serving) = connect(&hub, "open").await;
        ping(&mut open).await;
        let (release, holder) = hold_store(&hub).await;
        let back: Vec<_> = ["a", "b", "c", "d", "e", "f"]
            .into_iter()
            .map(|n| {
                let hub = Arc::clone(&hub);
                tokio::spawn(async move { connect(&hub, n).await })
            })
            .collect();
        // By the wall clock: with every thread waiting for the store the runtime's own timers stop too.
        let asked = std::time::Instant::now();
        std::thread::sleep(Duration::from_millis(300));
        ping(&mut open).await;
        let silent = asked.elapsed();
        let _ = release.send(());
        holder.join().unwrap();
        assert!(
            silent < Duration::from_secs(2),
            "the open link was silent for {silent:?}"
        );
        let mut links = Vec::new();
        for b in back {
            links.push(b.await.unwrap());
        }
        for (node, _) in &mut links {
            ping(node).await;
        }
        for n in ["a", "b", "c", "d", "e", "f"] {
            assert!(hub.router().is_connected(n), "{n}");
        }
        for (mut node, link) in links {
            node.close().await;
            link.await.unwrap().unwrap();
        }
        open.close().await;
        serving.await.unwrap().unwrap();
    }

    /// t-13529: the same for machines that leave: recording each one offline waits for the store.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn machines_that_leave_while_the_store_waits_do_not_stop_the_open_links() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut open, serving) = connect(&hub, "open").await;
        let mut leaving = Vec::new();
        for n in ["a", "b", "c", "d", "e", "f"] {
            leaving.push(connect(&hub, n).await);
        }
        let (release, holder) = hold_store(&hub).await;
        let mut ended = Vec::new();
        for (node, link) in leaving {
            drop(node);
            ended.push(link);
        }
        let asked = std::time::Instant::now();
        std::thread::sleep(Duration::from_millis(300));
        ping(&mut open).await;
        let silent = asked.elapsed();
        let _ = release.send(());
        holder.join().unwrap();
        assert!(
            silent < Duration::from_secs(2),
            "the open link was silent for {silent:?}"
        );
        for link in ended {
            let _ = link.await.unwrap();
        }
        for n in ["a", "b", "c", "d", "e", "f"] {
            assert!(!hub.router().is_connected(n), "{n}");
        }
        open.close().await;
        serving.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_link_closed_during_a_write_replays_without_a_duplicate() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut sender, sending) = connect(&hub, "sender").await;
        let (release, holder) = hold_store(&hub).await;
        sender
            .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", 1)))
            .await
            .unwrap();
        ping(&mut sender).await;
        assert_eq!(hub.event_writer.available_permits(), 0);
        sender.close().await;
        release.send(()).unwrap();
        holder.join().unwrap();
        sending.await.unwrap().unwrap();
        assert_eq!(hub.store().acked("sender").unwrap(), 1);
        let (mut retry, link) = connect(&hub, "sender").await;
        for seq in [1, 2] {
            retry
                .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", seq)))
                .await
                .unwrap();
        }
        assert_eq!(ack_of(&mut retry).await, 2);
        let seqs: Vec<_> = hub
            .store()
            .events_after(0, 20)
            .unwrap()
            .into_iter()
            .filter(|event| event.producer == "sender")
            .map(|event| event.seq)
            .collect();
        assert_eq!(seqs, [1, 2]);
        retry.close().await;
        link.await.unwrap().unwrap();
    }

    async fn key_sent(
        hub: &Hub,
        node: &mut Conn<DuplexStream>,
    ) -> (String, oneshot::Receiver<v1::CommandResponse>) {
        let reply = hub
            .router()
            .send(
                "sender",
                v1::CommandRequest {
                    command: Some(command_request::Command::TerminalInput(
                        v1::TerminalInput::default(),
                    )),
                    ..Default::default()
                },
            )
            .unwrap();
        let f = recv(node).await;
        assert_eq!(f.stream_id, STREAM_COMMANDS);
        (
            v1::CommandRequest::decode(f.payload.as_slice())
                .unwrap()
                .request_id,
            reply,
        )
    }

    #[tokio::test]
    async fn ten_terminal_answers_and_echoes_pass_a_held_write() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut sender, link) = connect(&hub, "sender").await;
        let (client, frames) = hub.router().client();
        let stream = hub
            .router()
            .open_relay("sender", &client, FIRST_DYNAMIC_STREAM, Some("t"));
        let (release, holder) = hold_store(&hub).await;
        sender
            .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", 1)))
            .await
            .unwrap();
        ping(&mut sender).await;
        for i in 0..10u8 {
            let (request_id, reply) = key_sent(&hub, &mut sender).await;
            let response = v1::CommandResponse {
                request_id,
                ..Default::default()
            };
            sender
                .send(&frame(STREAM_COMMANDS, 1, response.encode_to_vec()))
                .await
                .unwrap();
            sender.send(&frame(stream, 0, vec![i])).await.unwrap();
            tokio::time::timeout(Duration::from_secs(2), async {
                assert_eq!(reply.await.unwrap(), response);
                assert_eq!(frames.recv().await.unwrap().payload, [i]);
            })
            .await
            .expect("answer and echo before commit");
        }
        release.send(()).unwrap();
        holder.join().unwrap();
        assert_eq!(ack_of(&mut sender).await, 1);
        sender.close().await;
        link.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_deferred_frame_or_full_batch_still_allows_keys_to_leave() {
        for limit in [0, 1, WRITE_BATCH] {
            let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
            let (mut sender, link) = connect(&hub, "sender").await;
            let (release, holder) = hold_store(&hub).await;
            sender
                .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", 1)))
                .await
                .unwrap();
            ping(&mut sender).await;
            if limit == 0 {
                sender
                    .send(&frame(STREAM_EVENTS, kinds::AGENT_ACTIVITY, vec![]))
                    .await
                    .unwrap();
            }
            for i in 0..limit {
                let mut payload = online("sender", i as u64 + 2);
                if limit == 1 {
                    // Unknown length-delimited field 2000. Its length is a three-byte varint.
                    let n = WRITE_BATCH_BYTES - payload.len() - 5;
                    payload.extend([
                        0x82,
                        0x7d,
                        (n as u8) | 128,
                        ((n >> 7) as u8) | 128,
                        (n >> 14) as u8,
                    ]);
                    payload.resize(WRITE_BATCH_BYTES, 0);
                }
                sender
                    .send(&frame(STREAM_EVENTS, kinds::EVENT, payload))
                    .await
                    .unwrap();
            }
            sender
                .send(&frame(STREAM_CONTROL, kinds::PING, vec![]))
                .await
                .unwrap();
            tokio::task::yield_now().await;
            let _key = key_sent(&hub, &mut sender).await;
            release.send(()).unwrap();
            holder.join().unwrap();
            assert_eq!(recv(&mut sender).await.kind, kinds::PONG);
            assert_eq!(ack_of(&mut sender).await, limit as u64 + 1);
            sender.close().await;
            link.await.unwrap().unwrap();
        }
    }

    #[tokio::test]
    async fn a_gap_in_queued_events_asks_for_resume_once() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut sender, link) = connect(&hub, "sender").await;
        let (release, holder) = hold_store(&hub).await;
        sender
            .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", 1)))
            .await
            .unwrap();
        ping(&mut sender).await;
        for n in [3, 2, 3, 4] {
            sender
                .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", n)))
                .await
                .unwrap();
        }
        ping(&mut sender).await;
        release.send(()).unwrap();
        holder.join().unwrap();
        let gap = recv(&mut sender).await;
        assert_eq!(gap.kind, kinds::RESUME_OK);
        assert_eq!(
            v1::ResumeOk::decode(gap.payload.as_slice())
                .unwrap()
                .from_seq,
            2
        );
        let next = recv(&mut sender).await;
        assert_eq!(next.kind, kinds::EVENT_ACK);
        assert_eq!(
            v1::EventAck::decode(next.payload.as_slice())
                .unwrap()
                .up_to_seq,
            4
        );
        sender.close().await;
        link.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn revocation_and_replacement_settle_an_admitted_write() {
        use std::sync::atomic::{AtomicBool, Ordering};
        for revoke in [true, false] {
            let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
            let valid = Arc::new(AtomicBool::new(true));
            let check = Arc::clone(&valid);
            let (mut sender, link) =
                open_valid_link(&hub, "sender", &[], move || check.load(Ordering::SeqCst)).await;
            ping(&mut sender).await;
            let (release, holder) = hold_store(&hub).await;
            sender
                .send(&frame(STREAM_EVENTS, kinds::EVENT, online("sender", 1)))
                .await
                .unwrap();
            ping(&mut sender).await;
            assert_eq!(hub.event_writer.available_permits(), 0);
            let _replacement = if revoke {
                tokio::time::pause();
                valid.store(false, Ordering::SeqCst);
                tokio::time::advance(recheck() + Duration::from_millis(1)).await;
                tokio::time::resume();
                // The check runs off the link's task: its answer comes a moment later.
                tokio::time::timeout(Duration::from_secs(2), async {
                    loop {
                        let _ = sender
                            .send(&frame(STREAM_CONTROL, kinds::PING, vec![]))
                            .await;
                        let answer =
                            tokio::time::timeout(Duration::from_millis(100), sender.recv());
                        if !matches!(answer.await, Ok(Ok(Some(_)))) {
                            break;
                        }
                    }
                })
                .await
                .expect("the link stops at the no");
                None
            } else {
                Some(hub.router().register("sender"))
            };
            let _ = sender
                .send(&frame(STREAM_CONTROL, kinds::PING, vec![]))
                .await;
            assert!(!matches!(
                tokio::time::timeout(Duration::from_millis(100), sender.recv()).await,
                Ok(Ok(Some(_)))
            ));
            release.send(()).unwrap();
            holder.join().unwrap();
            let result = link.await.unwrap();
            assert_eq!(result.is_err(), revoke);
            assert_eq!(hub.store().acked("sender").unwrap(), 1);
        }
    }

    /// t-13529: the certificate check reads the store. While the store does not answer, the link answers pings, one check is open and no
    /// more; once it answers, a certificate removed meanwhile ends the link.
    #[tokio::test]
    async fn a_certificate_check_that_waits_for_the_store_does_not_silence_the_link() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (stands, asked) = (
            Arc::new(AtomicBool::new(true)),
            Arc::new(AtomicUsize::new(0)),
        );
        let (store, answer, count) = (Arc::clone(&hub), Arc::clone(&stands), Arc::clone(&asked));
        let (mut node, link) = open_valid_link(&hub, "idle", &[], move || {
            count.fetch_add(1, Ordering::SeqCst);
            let _store = store.store().lock().unwrap();
            answer.load(Ordering::SeqCst)
        })
        .await;
        ping(&mut node).await;
        let before = asked.load(Ordering::SeqCst);
        let (release, holder) = hold_store(&hub).await;
        for _ in 0..3 {
            tokio::time::pause();
            tokio::time::advance(recheck() + Duration::from_millis(1)).await;
            tokio::time::resume();
            tokio::time::timeout(Duration::from_secs(2), async {
                while asked.load(Ordering::SeqCst) == before {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .unwrap();
            ping(&mut node).await;
        }
        assert_eq!(asked.load(Ordering::SeqCst), before + 1);
        stands.store(false, Ordering::SeqCst);
        release.send(()).unwrap();
        holder.join().unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(2), async {
            while let Ok(Some(_)) = node.recv().await {}
            // The hub's close waits for this end to go.
            drop(node);
            link.await.unwrap()
        })
        .await
        .expect("the link ends at the first no");
        assert!(
            matches!(ended, Err(ServeError::Protocol(e)) if e.code == ErrorCode::AuthDeviceRevoked)
        );
    }

    /// t-13529: a check that panics ends the link, but does not tell the machine that it was removed.
    #[tokio::test]
    async fn a_certificate_check_that_panics_ends_the_link() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let broken = Arc::new(AtomicBool::new(false));
        let check = Arc::clone(&broken);
        let (mut node, link) = open_valid_link(&hub, "n", &[], move || {
            assert!(!check.load(Ordering::SeqCst), "the check is broken");
            true
        })
        .await;
        ping(&mut node).await;
        broken.store(true, Ordering::SeqCst);
        tokio::time::pause();
        tokio::time::advance(recheck() + Duration::from_millis(1)).await;
        tokio::time::resume();
        let ended = tokio::time::timeout(Duration::from_secs(2), link)
            .await
            .expect("the link ends")
            .unwrap();
        assert!(matches!(ended, Err(ServeError::EventWriter(e)) if e.is_panic()));
        assert!(!matches!(
            node.recv().await,
            Err(TransportError::Refused(_))
        ));
    }

    /// t-13529: a busy node's own ping lies unread behind the events the hub does not read while it stores. The hub pings it instead,
    /// every 10 s and only meanwhile.
    #[tokio::test]
    async fn a_node_whose_events_wait_for_the_store_is_pinged_until_they_are_stored() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "busy").await;
        let (release, holder) = hold_store(&hub).await;
        node.send(&frame(STREAM_EVENTS, kinds::EVENT, online("busy", 1)))
            .await
            .unwrap();
        ping(&mut node).await;
        let last = WRITE_BATCH as u64 + 4;
        for seq in 2..=last {
            node.send(&frame(STREAM_EVENTS, kinds::EVENT, online("busy", seq)))
                .await
                .unwrap();
        }
        node.send(&frame(STREAM_CONTROL, kinds::PING, b"unread".to_vec()))
            .await
            .unwrap();
        for _ in 0..3 {
            assert!(
                tokio::time::timeout(Duration::from_millis(50), node.recv())
                    .await
                    .is_err(),
                "nothing before its time"
            );
            tokio::time::pause();
            tokio::time::advance(STORING_PING + Duration::from_millis(1)).await;
            tokio::time::resume();
            let f = recv(&mut node).await;
            assert_eq!((f.stream_id, f.kind), (STREAM_CONTROL, kinds::PING));
        }
        release.send(()).unwrap();
        holder.join().unwrap();
        let mut ponged = false;
        loop {
            let f = recv(&mut node).await;
            match (f.stream_id, f.kind) {
                (STREAM_CONTROL, kinds::PONG) => ponged = f.payload == b"unread",
                (STREAM_EVENTS, kinds::EVENT_ACK) => {
                    let ack = v1::EventAck::decode(f.payload.as_slice()).unwrap();
                    if ack.up_to_seq == last && ponged {
                        break;
                    }
                }
                other => panic!("unexpected frame {other:?}"),
            }
            if ponged && hub.store().acked("busy").unwrap() == last {
                break;
            }
        }
        // An idle link is never pinged.
        while let Ok(f) = tokio::time::timeout(Duration::from_millis(150), node.recv()).await {
            assert_eq!(f.unwrap().unwrap().kind, kinds::EVENT_ACK);
        }
        tokio::time::pause();
        tokio::time::advance(STORING_PING + Duration::from_millis(1)).await;
        tokio::time::resume();
        assert!(tokio::time::timeout(Duration::from_millis(50), node.recv())
            .await
            .is_err());
        node.close().await;
        link.await.unwrap().unwrap();
    }

    /// t-13529: one node's event holds the hub's lock while the store does not answer. Another node's board call and an agent's activity
    /// line need that lock; the link that brought them answers pings, and the call is answered once the store does.
    #[tokio::test]
    async fn a_board_call_and_an_activity_line_behind_a_held_store_do_not_silence_the_link() {
        for call in [true, false] {
            let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
            let (mut writer, writing) = connect(&hub, "writer").await;
            let caps = [agora_protocol::handshake::AGENT_ACTIVITY_V1];
            let (mut peer, peering) = open_link(&hub, "peer", &caps).await;
            ping(&mut peer).await;
            let (release, holder) = hold_store(&hub).await;
            writer
                .send(&frame(STREAM_EVENTS, kinds::EVENT, online("writer", 1)))
                .await
                .unwrap();
            tokio::time::timeout(Duration::from_secs(2), async {
                while hub.lock_free() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .expect("the write holds the hub's lock");
            let sent = if call {
                let call = v1::BoardCall {
                    origin: "peer".into(),
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: "task_list".into(),
                    arguments_json: "{}".into(),
                    ..Default::default()
                };
                let req = v1::CommandRequest {
                    request_id: "board-1".into(),
                    command: Some(command_request::Command::BoardCall(call)),
                    ..Default::default()
                };
                frame(STREAM_COMMANDS, 0, req.encode_to_vec())
            } else {
                let line = v1::AgentActivity {
                    agent_id: "a".into(),
                    node_id: "peer".into(),
                    ..Default::default()
                };
                frame(STREAM_EVENTS, kinds::AGENT_ACTIVITY, line.encode_to_vec())
            };
            peer.send(&sent).await.unwrap();
            ping(&mut peer).await;
            ping(&mut peer).await;
            assert!(!hub.lock_free(), "the store was held all the while");
            release.send(()).unwrap();
            holder.join().unwrap();
            if call {
                let f = recv(&mut peer).await;
                assert_eq!((f.stream_id, f.kind), (STREAM_COMMANDS, 1));
                let answer = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                assert_eq!(answer.request_id, "board-1");
            }
            ping(&mut peer).await;
            peer.close().await;
            peering.await.unwrap().unwrap();
            writer.close().await;
            writing.await.unwrap().unwrap();
        }
    }

    /// t-13529: a node's call waits for the store outside the link's task, and what the node sent after it still comes after it: two calls
    /// and two events, sent alternately while the store does not answer, are in the hub's log in the order they were sent.
    #[tokio::test]
    async fn a_nodes_calls_and_events_keep_their_order_behind_a_held_store() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let workspace = |id: &str, seq: u64| {
            let e = v1::Event {
                producer_id: id.into(),
                seq,
                at_ms: seq,
                body: Some(v1::event::Body::WorkspaceRegistered(
                    v1::WorkspaceRegistered {
                        workspace_id: "w".into(),
                        node_id: id.into(),
                        project_id: "p".into(),
                        path: "/proj".into(),
                        ..Default::default()
                    },
                )),
            };
            frame(STREAM_EVENTS, kinds::EVENT, e.encode_to_vec())
        };
        // The project is on two machines, so its board is the hub's.
        let mut links = Vec::new();
        for id in ["beta", "alpha"] {
            let (mut node, link) = connect(&hub, id).await;
            let event = |seq: u64, body| {
                let e = v1::Event {
                    producer_id: id.into(),
                    seq,
                    at_ms: seq,
                    body: Some(body),
                };
                frame(STREAM_EVENTS, kinds::EVENT, e.encode_to_vec())
            };
            for f in [
                frame(STREAM_EVENTS, kinds::EVENT, online(id, 1)),
                workspace(id, 2),
                event(
                    3,
                    v1::event::Body::AgentStarted(v1::AgentStarted {
                        agent_id: "a".into(),
                        node_id: id.into(),
                        project_id: "p".into(),
                        kind: "shell".into(),
                        ..Default::default()
                    }),
                ),
            ] {
                node.send(&f).await.unwrap();
            }
            while ack_of(&mut node).await < 3 {}
            links.push((node, link));
        }
        let (mut node, link) = links.pop().unwrap();

        let call = |title: &str| {
            let req = v1::CommandRequest {
                request_id: title.into(),
                command: Some(command_request::Command::BoardCall(v1::BoardCall {
                    origin: "alpha".into(),
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: "task_create".into(),
                    arguments_json: serde_json::json!({"title": title, "depends_on": []})
                        .to_string(),
                    ..Default::default()
                })),
                ..Default::default()
            };
            frame(STREAM_COMMANDS, 0, req.encode_to_vec())
        };
        let (release, holder) = hold_store(&hub).await;
        node.send(&call("first call")).await.unwrap();
        node.send(&workspace("alpha", 4)).await.unwrap();
        // Answered while the first call waits: the link lives, and the event behind the call was read.
        ping(&mut node).await;
        assert_eq!(
            hub.event_writer.available_permits(),
            1,
            "the event is not being stored before the call is done"
        );
        node.send(&call("second call")).await.unwrap();
        node.send(&workspace("alpha", 5)).await.unwrap();
        release.send(()).unwrap();
        holder.join().unwrap();

        let mut answers = Vec::new();
        let mut acked = 0;
        while answers.len() < 2 || acked < 5 {
            let f = recv(&mut node).await;
            match (f.stream_id, f.kind) {
                (STREAM_COMMANDS, 1) => {
                    let answer = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                    answers.push(answer.request_id);
                }
                (STREAM_EVENTS, kinds::EVENT_ACK) => {
                    acked = v1::EventAck::decode(f.payload.as_slice())
                        .unwrap()
                        .up_to_seq;
                }
                _ => {}
            }
        }
        assert_eq!(answers, ["first call", "second call"]);
        let log = hub.subscribe(Some(0)).unwrap().backlog.all().unwrap();
        let order: Vec<&str> = log
            .iter()
            .filter_map(|d| {
                let text = format!("{:?}", d.event.body);
                match (d.event.producer_id.as_str(), d.event.seq) {
                    ("alpha", 4) => Some("event 4"),
                    ("alpha", 5) => Some("event 5"),
                    ("alpha", _) => None,
                    _ if text.contains("first call") => Some("first call"),
                    _ if text.contains("second call") => Some("second call"),
                    _ => None,
                }
            })
            .collect();
        assert_eq!(order, ["first call", "event 4", "second call", "event 5"]);
        node.close().await;
        link.await.unwrap().unwrap();
    }

    #[test]
    fn a_slow_store_is_said_at_most_once_a_minute() {
        let last = std::sync::Mutex::new(None);
        let t = std::time::Instant::now();
        assert!(say_storing(&last, t));
        assert!(!say_storing(&last, t + Duration::from_secs(59)));
        assert!(say_storing(&last, t + Duration::from_secs(60)));
        assert!(!say_storing(&last, t + Duration::from_secs(61)));
    }

    #[tokio::test]
    async fn a_node_that_stopped_reading_does_not_keep_the_next_writer_permit() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut owner, owner_link) = connect(&hub, "c").await;
        let (mut slow, slow_link) = connect(&hub, "a").await;
        let (mut peer, peer_link) = connect(&hub, "b").await;
        let (release, holder) = hold_store(&hub).await;
        for (node, id) in [(&mut owner, "c"), (&mut slow, "a")] {
            node.send(&frame(STREAM_EVENTS, kinds::EVENT, online(id, 1)))
                .await
                .unwrap();
            // The pong proves this link has polled its write at least once.
            ping(node).await;
        }
        // Larger than open_valid_link's 8 KiB duplex. Keep the receiver so
        // the command stays live. A does not read it until B has its ack.
        let _reply = hub
            .router()
            .send(
                "a",
                v1::CommandRequest {
                    idempotency_key: "x".repeat(32 * 1024),
                    command: Some(command_request::Command::TerminalInput(
                        v1::TerminalInput::default(),
                    )),
                    ..Default::default()
                },
            )
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while hub.router().node_load().1 == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        peer.send(&frame(STREAM_EVENTS, kinds::EVENT, online("b", 1)))
            .await
            .unwrap();
        ping(&mut peer).await;
        release.send(()).unwrap();
        holder.join().unwrap();
        assert_eq!(ack_of(&mut peer).await, 1);
        assert_eq!(recv(&mut slow).await.stream_id, STREAM_COMMANDS);
        assert_eq!(ack_of(&mut slow).await, 1);
        assert_eq!(ack_of(&mut owner).await, 1);
        for mut node in [owner, slow, peer] {
            node.close().await;
        }
        for link in [owner_link, slow_link, peer_link] {
            link.await.unwrap().unwrap();
        }
    }

    fn last_pos(hub: &Hub) -> u64 {
        hub.store()
            .lock()
            .unwrap()
            .query_row("SELECT COALESCE(MAX(pos), 0) FROM events", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap() as u64
    }

    /// No acknowledgement comes within `within` (other frames are passed over).
    async fn no_ack_within(node: &mut Conn<DuplexStream>, within: Duration) {
        let end = tokio::time::Instant::now() + within;
        while let Ok(f) = tokio::time::timeout_at(end, node.recv()).await {
            let f = f.unwrap().expect("open node link");
            assert_ne!(
                (f.stream_id, f.kind),
                (STREAM_EVENTS, kinds::EVENT_ACK),
                "acknowledged before a standby held it"
            );
        }
    }

    async fn ack_of(node: &mut Conn<DuplexStream>) -> u64 {
        loop {
            let f = recv(node).await;
            if (f.stream_id, f.kind) == (STREAM_EVENTS, kinds::EVENT_ACK) {
                return v1::EventAck::decode(f.payload.as_slice())
                    .unwrap()
                    .up_to_seq;
            }
        }
    }

    /// ADR-0086 section 2 (t-947 4d-2): while a standby is attached, a machine's events are acknowledged only once a standby holds their
    /// position; once it does, and once none is attached, at once as before.
    #[tokio::test]
    async fn a_machines_acknowledgement_waits_for_an_attached_standby() {
        use crate::server::replica::Held;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "n").await;
        let r = hub.replication();
        r.hold_for_test(
            "standby",
            Some(Held {
                pos: last_pos(&hub),
                flushed: 0,
            }),
        );
        for seq in [1, 2] {
            node.send(&frame(STREAM_EVENTS, kinds::EVENT, online("n", seq)))
                .await
                .unwrap();
        }
        no_ack_within(&mut node, Duration::from_millis(400)).await;
        r.hold_for_test(
            "standby",
            Some(Held {
                pos: last_pos(&hub),
                flushed: 0,
            }),
        );
        assert_eq!(
            ack_of(&mut node).await,
            2,
            "released once the standby holds it"
        );
        // No standby attached any more: acknowledged at once, as a hub without one does.
        r.hold_for_test("standby", None);
        node.send(&frame(STREAM_EVENTS, kinds::EVENT, online("n", 3)))
            .await
            .unwrap();
        assert_eq!(ack_of(&mut node).await, 3);
        node.close().await;
        link.await.unwrap().unwrap();
    }

    /// Where the hub holds `n`'s event `seq`, once it is stored.
    async fn stored_at(hub: &Hub, seq: u64) -> u64 {
        let end = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let pos: Option<i64> = hub
                .store()
                .lock()
                .unwrap()
                .query_row(
                    "SELECT pos FROM events WHERE producer = 'n' AND seq = ?1",
                    [seq as i64],
                    |r| r.get(0),
                )
                .ok();
            if let Some(p) = pos {
                return p as u64;
            }
            assert!(tokio::time::Instant::now() < end, "event {seq} not stored");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn standby_at(hub: &Hub, pos: u64) {
        hub.replication().hold_for_test(
            "standby",
            Some(crate::server::replica::Held { pos, flushed: 0 }),
        );
    }

    /// t-6238 (the event resend audit's S5): an event at a number the hub holds another event at ends the link. A node that agreed
    /// `events.refused.v1` is told so first, with the number and a stable code; one that did not sees only the end, as before.
    /// Nothing is stored. (The watermark is put back by hand: no path on main reaches a divergence, the audit's R0.)
    #[tokio::test]
    async fn a_divergent_event_ends_the_link_and_only_a_node_that_agreed_is_told_which() {
        for agreed in [true, false] {
            let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
            let (mut node, link) = connect(&hub, "n").await;
            send_alone(&mut node, &hub, 1).await;
            send_alone(&mut node, &hub, 2).await;
            drop(node);
            let _ = link.await;
            hub.store()
                .lock()
                .unwrap()
                .execute("UPDATE producers SET last_seq = 1 WHERE producer = 'n'", [])
                .unwrap();
            // The node's own events (the hub records each link's opening and end beside them).
            let nodes = |hub: &Hub| {
                let all = hub.store().events_after(0, 100).unwrap();
                all.into_iter()
                    .filter(|e| e.producer == "n")
                    .collect::<Vec<_>>()
            };
            let before = nodes(&hub);

            let caps: &[&str] = if agreed {
                &[agora_protocol::handshake::EVENTS_REFUSED_V1]
            } else {
                &[]
            };
            let (mut node, link) = open_link(&hub, "n", caps).await;
            let mut other = v1::Event::decode(online("n", 2).as_slice()).unwrap();
            other.at_ms += 1;
            node.send(&frame(STREAM_EVENTS, kinds::EVENT, other.encode_to_vec()))
                .await
                .unwrap();
            let mut refused = Vec::new();
            while let Ok(Ok(Some(f))) =
                tokio::time::timeout(Duration::from_secs(2), node.recv()).await
            {
                if (f.stream_id, f.kind) == (STREAM_EVENTS, kinds::EVENT_REFUSED) {
                    refused.push(v1::EventRefused::decode(f.payload.as_slice()).unwrap());
                }
            }
            assert!(matches!(
                link.await.unwrap(),
                Err(ServeError::Divergent { seq: 2 })
            ));
            if agreed {
                let [r] = refused.as_slice() else {
                    panic!("one EventRefused: {refused:?}");
                };
                assert_eq!(r.seq, 2);
                let error = r.error.as_ref().unwrap();
                assert_eq!(error.code, "hub.event_divergent");
                assert_eq!(
                    error.params["seq"].value,
                    Some(v1::param_value::Value::Int(2))
                );
            } else {
                assert!(refused.is_empty(), "{refused:?}");
            }
            assert_eq!(nodes(&hub), before);
        }
    }

    /// One event a batch: sent, then waited for until stored (so the next comes in a batch of its own).
    async fn send_alone(node: &mut Conn<DuplexStream>, hub: &Hub, seq: u64) -> u64 {
        node.send(&frame(STREAM_EVENTS, kinds::EVENT, online("n", seq)))
            .await
            .unwrap();
        stored_at(hub, seq).await
    }

    /// Batches are released in order and only as far as the standby holds: the first while the second is not held yet (agent-113's
    /// review of t-947 4d-2).
    #[tokio::test]
    async fn a_machines_acknowledgement_is_released_as_far_as_the_standby_holds() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "n").await;
        standby_at(&hub, last_pos(&hub));
        let first = send_alone(&mut node, &hub, 1).await;
        let second = send_alone(&mut node, &hub, 2).await;
        assert!(second > first);
        no_ack_within(&mut node, Duration::from_millis(300)).await;
        standby_at(&hub, first);
        assert_eq!(ack_of(&mut node).await, 1, "the first batch alone");
        no_ack_within(&mut node, Duration::from_millis(300)).await;
        standby_at(&hub, second);
        assert_eq!(ack_of(&mut node).await, 2);
        node.close().await;
        link.await.unwrap().unwrap();
    }

    /// Past 64 batches waiting, the newest are merged: the acknowledgement can come later, never earlier, and the last one names the
    /// last event.
    #[tokio::test]
    async fn waiting_batches_past_the_limit_are_merged_and_only_ever_acknowledged_later() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "n").await;
        standby_at(&hub, last_pos(&hub));
        let mut at = Vec::new();
        for seq in 1..=70 {
            at.push(send_alone(&mut node, &hub, seq).await);
        }
        no_ack_within(&mut node, Duration::from_millis(300)).await;
        // Held as far as event 10: acknowledged as far as 10.
        standby_at(&hub, at[9]);
        assert_eq!(ack_of(&mut node).await, 10);
        // Held as far as event 65: the batches 64..=70 are one now, so no further than 63.
        standby_at(&hub, at[64]);
        assert_eq!(
            ack_of(&mut node).await,
            63,
            "merged batches wait for the last of them"
        );
        no_ack_within(&mut node, Duration::from_millis(300)).await;
        standby_at(&hub, at[69]);
        assert_eq!(ack_of(&mut node).await, 70);
        node.close().await;
        link.await.unwrap().unwrap();
    }

    /// A standby detached while it holds acknowledgements back: they go at once.
    #[tokio::test]
    async fn a_standby_detached_while_acknowledgements_wait_releases_them() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "n").await;
        standby_at(&hub, last_pos(&hub));
        send_alone(&mut node, &hub, 1).await;
        send_alone(&mut node, &hub, 2).await;
        no_ack_within(&mut node, Duration::from_millis(300)).await;
        hub.replication().hold_for_test("standby", None);
        assert_eq!(ack_of(&mut node).await, 2);
        node.close().await;
        link.await.unwrap().unwrap();
    }

    /// Events sent again after a reconnect (held already) while a standby is behind them: acknowledged only once it holds where they
    /// are held.
    #[tokio::test]
    async fn events_sent_again_wait_for_the_standby_to_hold_where_they_are() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "n").await;
        let before = last_pos(&hub);
        send_alone(&mut node, &hub, 1).await;
        let second = send_alone(&mut node, &hub, 2).await;
        assert_eq!(ack_of(&mut node).await, 2, "no standby yet: at once");
        node.close().await;
        link.await.unwrap().unwrap();
        // The machine dials again and sends 1 and 2 again (it did not get the acknowledgement, say); a standby is attached, behind them.
        standby_at(&hub, before);
        let (mut node, link) = connect(&hub, "n").await;
        for seq in [1, 2] {
            node.send(&frame(STREAM_EVENTS, kinds::EVENT, online("n", seq)))
                .await
                .unwrap();
        }
        no_ack_within(&mut node, Duration::from_millis(400)).await;
        standby_at(&hub, second);
        assert_eq!(ack_of(&mut node).await, 2);
        node.close().await;
        link.await.unwrap().unwrap();
    }

    /// The hub dies while it holds a machine's acknowledgement back for a standby: nothing is lost. The machine keeps what was not
    /// acknowledged and sends it to the next hub (here one that holds none of it, as a standby's copy that never got it), which takes it.
    #[tokio::test]
    async fn events_held_back_from_the_acknowledgement_reach_the_next_hub() {
        use crate::server::replica::Held;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "n").await;
        hub.replication().hold_for_test(
            "standby",
            Some(Held {
                pos: last_pos(&hub),
                flushed: 0,
            }),
        );
        let buffered: Vec<Vec<u8>> = (1..=3).map(|seq| online("n", seq)).collect();
        for e in &buffered {
            node.send(&frame(STREAM_EVENTS, kinds::EVENT, e.clone()))
                .await
                .unwrap();
        }
        no_ack_within(&mut node, Duration::from_millis(400)).await;
        // The hub dies: its link ends without a word.
        link.abort();
        drop(node);
        // The next hub (the standby's copy, which never got these): asked from 1, it takes the machine's buffer.
        let next = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&next, "n").await;
        for e in &buffered {
            node.send(&frame(STREAM_EVENTS, kinds::EVENT, e.clone()))
                .await
                .unwrap();
        }
        assert_eq!(ack_of(&mut node).await, 3, "every buffered event taken");
        let held: i64 = next
            .store()
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM events WHERE producer = 'n' AND seq BETWEEN 1 AND 3",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(held, 3);
        node.close().await;
        link.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_batch_preserves_gap_replies_and_resync_control_frames() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "n").await;
        // The gap has to be reported before the later valid events in the same burst are processed.
        for seq in [2, 1, 2, 4] {
            node.send(&frame(STREAM_EVENTS, kinds::EVENT, online("n", seq)))
                .await
                .unwrap();
        }
        node.send(&frame(STREAM_CONTROL, kinds::SNAPSHOT_REQUIRED, Vec::new()))
            .await
            .unwrap();
        node.send(&frame(STREAM_EVENTS, kinds::EVENT, online("n", 4)))
            .await
            .unwrap();

        for expected in [1, 3] {
            let reply = recv(&mut node).await;
            assert_eq!(reply.kind, kinds::RESUME_OK);
            assert_eq!(
                v1::ResumeOk::decode(reply.payload.as_slice())
                    .unwrap()
                    .from_seq,
                expected
            );
        }
        let reply = recv(&mut node).await;
        assert_eq!(reply.kind, kinds::EVENT_ACK);
        assert_eq!(
            v1::EventAck::decode(reply.payload.as_slice())
                .unwrap()
                .up_to_seq,
            4
        );
        let seqs: Vec<_> = hub
            .store()
            .events_after(0, 20)
            .unwrap()
            .into_iter()
            .filter(|event| event.producer == "n")
            .map(|event| event.seq)
            .collect();
        assert_eq!(seqs, [1, 2, 4]);
        assert_eq!(hub.store().resync_count().unwrap(), 1);
        node.close().await;
        link.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_cancelled_wait_can_still_settle_its_admitted_event_before_link_cleanup() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let mut session = NodeSession::new(hub.shared_store(), "n", &support());
        session.hello(&hello(), 1).unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        let (registration, _, generation) = hub.node_link_opened("n", vec![], 1).unwrap();
        let (release, holder) = hold_store(&hub).await;
        let mut events = NodeEvents {
            session: Some(session),
            writing: None,
        };
        let mut waiting = Box::pin(events.write(&hub, VecDeque::from([online("n", 1)])));
        tokio::select! {
            biased;
            _ = &mut waiting => panic!("write returned while the store is held"),
            () = std::future::ready(()) => {}
        }
        drop(waiting);

        assert!(events.writing.is_some());
        assert_eq!(hub.event_writer.available_permits(), 0);
        release.send(()).unwrap();
        assert_eq!(events.settle().await.unwrap().acked, Some(1));
        holder.join().unwrap();
        assert!(hub.node_link_closed(registration, generation, false, 1, 2));
        assert_eq!(hub.store().acked("n").unwrap(), 1);
        assert!(!hub.view().0.nodes["n"].online);
    }

    /// alpha's agent hands its task to beta's, whose machine answers the message with `refusal`. The task is back with alpha's agent
    /// after it. Returns the code and parameters alpha gets, or `None` when it left (`giver_leaves`) before beta answered.
    async fn refused_handoff(giver_leaves: bool, refusal: &Error) -> Option<v1::ErrorInfo> {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (mut alpha, alpha_link) = connect(&hub, "alpha").await;
        let (mut beta, beta_link) = connect(&hub, "beta").await;

        let register = |node: &str, seq: u64, body| {
            v1::Event {
                producer_id: node.into(),
                seq,
                at_ms: 1000 + seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        for (conn, node) in [(&mut alpha, "alpha"), (&mut beta, "beta")] {
            for (seq, body) in [
                (
                    1,
                    v1::event::Body::NodeOnline(v1::NodeOnline {
                        node_id: node.into(),
                        hostname: node.into(),
                        ..Default::default()
                    }),
                ),
                (
                    2,
                    v1::event::Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                        workspace_id: "w".into(),
                        node_id: node.into(),
                        project_id: "p".into(),
                        path: "/proj".into(),
                        ..Default::default()
                    }),
                ),
                (
                    3,
                    v1::event::Body::AgentStarted(v1::AgentStarted {
                        agent_id: "a".into(),
                        node_id: node.into(),
                        project_id: "p".into(),
                        kind: "shell".into(),
                        ..Default::default()
                    }),
                ),
            ] {
                conn.send(&frame(
                    STREAM_EVENTS,
                    kinds::EVENT,
                    register(node, seq, body),
                ))
                .await
                .unwrap();
            }
            loop {
                let ack = recv(conn).await;
                if ack.kind == kinds::EVENT_ACK
                    && v1::EventAck::decode(ack.payload.as_slice())
                        .unwrap()
                        .up_to_seq
                        >= 3
                {
                    break;
                }
            }
        }

        let board = |node: &str, tool: &str, args: serde_json::Value| -> serde_json::Value {
            let call = v1::BoardCall {
                origin: node.into(),
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: tool.into(),
                arguments_json: args.to_string(),
                ..Default::default()
            };
            match hub.board_call(node, &call, 2000).verdict {
                crate::board::Verdict::Done { result, is_error } => {
                    assert!(!is_error);
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
                }
                other => panic!("unexpected verdict: {other:?}"),
            }
        };
        let task_id = board(
            "alpha",
            "task_create",
            serde_json::json!({"title": "t1", "depends_on": []}),
        )["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        board(
            "alpha",
            "task_claim",
            serde_json::json!({"task_id": task_id}),
        );

        let req = v1::CommandRequest {
            request_id: "handoff-1".into(),
            idempotency_key: String::new(),
            target_node: String::new(),
            command: Some(command_request::Command::BoardCall(v1::BoardCall {
                origin: "alpha".into(),
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: "handoff".into(),
                arguments_json: serde_json::json!({
                    "to": "beta/a",
                    "task_id": task_id,
                    "summary": "s",
                    "refs": []
                })
                .to_string(),
                ..Default::default()
            })),
        };
        alpha
            .send(&frame(STREAM_COMMANDS, 0, req.encode_to_vec()))
            .await
            .unwrap();
        let forwarded = loop {
            let f = recv(&mut beta).await;
            if f.stream_id == STREAM_COMMANDS && f.kind == 0 {
                break v1::CommandRequest::decode(f.payload.as_slice()).unwrap();
            }
        };

        if giver_leaves {
            alpha.close().await;
        }
        let err_resp = v1::CommandResponse {
            request_id: forwarded.request_id,
            result: Some(command_response::Result::Err(refusal.to_info())),
        };
        beta.send(&frame(STREAM_COMMANDS, 1, err_resp.encode_to_vec()))
            .await
            .unwrap();

        let told = if giver_leaves {
            None
        } else {
            let answer = loop {
                let f = recv(&mut alpha).await;
                if f.stream_id == STREAM_COMMANDS && f.kind == 1 {
                    break v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                }
            };
            assert_eq!(answer.request_id, "handoff-1");
            let Some(command_response::Result::Err(e)) = answer.result else {
                panic!("not refused: {answer:?}");
            };
            Some(e)
        };

        let mut reverted = false;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let tasks = board("beta", "task_list", serde_json::json!({}));
            if tasks[0]["owner"] == "alpha/a" {
                reverted = true;
                break;
            }
        }
        beta.close().await;
        let _ = beta_link.await;
        if !giver_leaves {
            alpha.close().await;
        }
        let _ = alpha_link.await;
        assert!(reverted, "a refused handoff gives the task back");
        told
    }

    #[tokio::test]
    async fn handoff_reverts_when_giver_disconnects_before_receiver_rejects() {
        let gone = Error::new(ErrorCode::AgentNotFound).with("agent_id", "a");
        assert_eq!(refused_handoff(true, &gone).await, None);
    }

    /// t-14036: the giver is told why the receiver's machine refused, never that a machine that answered is offline.
    #[tokio::test]
    async fn a_refused_handoff_says_the_receivers_machines_own_reason() {
        let busy = Error::new(ErrorCode::MeshRateLimited);
        assert_eq!(refused_handoff(false, &busy).await, Some(busy.to_info()));
        let unknown = Error::new(ErrorCode::MeshRecipientUnknown)
            .with("to", "beta/a")
            .to_info();
        for gone in [
            Error::new(ErrorCode::MeshRecipientUnknown).with("to", "a"),
            Error::new(ErrorCode::AgentNotFound).with("agent_id", "a"),
        ] {
            assert_eq!(refused_handoff(false, &gone).await, Some(unknown.clone()));
        }
        let full = |to: &str| Error::new(ErrorCode::MeshInboxFull).with("to", to);
        assert_eq!(
            refused_handoff(false, &full("a")).await,
            Some(full("beta/a").to_info())
        );
    }

    /// #996: a machine whose connection ends while the store refuses writes is recorded offline once the store works again, with
    /// no reconnect, no restart and nothing else happening on the hub. Before, the failed `NodeLink { up: false }` was dropped and
    /// the machine that had left stayed online in every view until it came back or the hub restarted.
    #[tokio::test]
    async fn a_machine_that_leaves_while_the_store_refuses_writes_is_shown_offline_once_it_works() {
        let path = std::env::temp_dir().join(format!("agora-996-{}.db", std::process::id()));
        let remove = |path: &std::path::Path| {
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
            }
        };
        remove(&path);
        let hub = Arc::new(Hub::open(SqliteStore::open(&path).unwrap()).unwrap());
        let (mut node, link) = connect(&hub, "n").await;
        assert!(hub.view().0.nodes["n"].online);
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        node.close().await;
        link.await.unwrap().unwrap();
        assert!(!hub.router().is_connected("n"));
        assert!(hub.has_unrecorded());
        // The retry fails at least once while the store still refuses.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(hub.has_unrecorded());
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let offline = tokio::time::timeout(Duration::from_secs(10), async {
            while hub.view().0.nodes["n"].online {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        // The retry task lets go once it is done, so a later close can start another.
        let released = tokio::time::timeout(Duration::from_secs(5), async {
            while hub
                .recording_later
                .load(std::sync::atomic::Ordering::Acquire)
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        let rebuilt = crate::projection::View::rebuild(hub.store()).unwrap().0;
        drop(hub);
        remove(&path);
        assert!(offline.is_ok(), "the machine that left stayed online");
        assert!(released.is_ok(), "the retry task kept its claim");
        assert!(!rebuilt.nodes["n"].online);
    }
    /// #1036 (Codex review): a machine whose end the store refused, and whose redial then writes that end and its new `up`
    /// together, is asked to hand over its local board work (`BoardJoin`) by the redial itself, even when it sends no event (an
    /// idle node that is caught up only resumes and answers pings, ADR-0054) and no retry task is left to look at membership
    /// (the redial wrote the end before the closing connection checked for one). Before, the ask waited for the node's next event.
    #[tokio::test]
    async fn an_idle_machine_whose_redial_writes_its_end_is_asked_to_rejoin_the_board() {
        let path = std::env::temp_dir().join(format!("agora-1036-{}.db", std::process::id()));
        let remove = |path: &std::path::Path| {
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
            }
        };
        remove(&path);
        let hub = Arc::new(Hub::open(SqliteStore::open(&path).unwrap()).unwrap());
        let mut links = Vec::new();
        for node in ["alpha", "beta", "gamma"] {
            let (mut conn, link) = open_link(&hub, node, &["board.join"]).await;
            for (seq, body) in [
                (
                    1,
                    v1::event::Body::NodeOnline(v1::NodeOnline {
                        node_id: node.into(),
                        ..Default::default()
                    }),
                ),
                (
                    2,
                    v1::event::Body::AgentStarted(v1::AgentStarted {
                        agent_id: "a".into(),
                        node_id: node.into(),
                        project_id: "p".into(),
                        kind: "shell".into(),
                        ..Default::default()
                    }),
                ),
            ] {
                let event = v1::Event {
                    producer_id: node.into(),
                    seq,
                    at_ms: seq,
                    body: Some(body),
                };
                conn.send(&frame(STREAM_EVENTS, kinds::EVENT, event.encode_to_vec()))
                    .await
                    .unwrap();
            }
            // Other frames (the `BoardJoin` asks of the project becoming shared) are left unanswered.
            loop {
                let f = recv(&mut conn).await;
                if f.kind == kinds::EVENT_ACK
                    && v1::EventAck::decode(f.payload.as_slice())
                        .unwrap()
                        .up_to_seq
                        >= 2
                {
                    break;
                }
            }
            links.push((conn, link));
        }
        assert!(hub.board_membership(now_ms()).is_empty());
        for node in ["alpha", "beta", "gamma"] {
            hub.board_join_settled(node, "p");
        }

        // No retry task will look at membership: as when the redial wrote the end before the closing connection checked.
        hub.recording_later
            .store(true, std::sync::atomic::Ordering::Release);
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        let (mut alpha, alpha_link) = links.remove(0);
        alpha.close().await;
        alpha_link.await.unwrap().unwrap();
        assert!(hub.has_unrecorded());
        assert!(hub.view().0.nodes["alpha"].online);
        other.execute_batch("DROP TRIGGER no_events;").unwrap();

        // The redial: resume and a ping, no event.
        let (mut alpha, alpha_link) = open_link(&hub, "alpha", &["board.join"]).await;
        assert!(!hub.has_unrecorded());
        alpha
            .send(&frame(STREAM_CONTROL, kinds::PING, b"ping".to_vec()))
            .await
            .unwrap();
        let (mut ponged, mut asked) = (false, Vec::new());
        let seen = tokio::time::timeout(Duration::from_secs(2), async {
            while !(ponged && !asked.is_empty()) {
                let f = alpha.recv().await.unwrap().expect("open node link");
                if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PONG) {
                    ponged = true;
                } else if (f.stream_id, f.kind) == (STREAM_COMMANDS, 0) {
                    if let Some(command_request::Command::BoardJoin(j)) =
                        v1::CommandRequest::decode(f.payload.as_slice())
                            .unwrap()
                            .command
                    {
                        asked.push(j.project_id);
                    }
                }
            }
        })
        .await;
        let left_over = hub.board_membership(now_ms());
        hub.recording_later
            .store(false, std::sync::atomic::Ordering::Release);
        alpha.close().await;
        let _ = alpha_link.await;
        for (mut conn, link) in links {
            conn.close().await;
            let _ = link.await;
        }
        drop(hub);
        remove(&path);
        assert!(ponged, "the redialled node got no pong");
        assert!(
            seen.is_ok(),
            "the redialled node was not asked to rejoin the board"
        );
        assert_eq!(asked, ["p"]);
        assert!(left_over.is_empty(), "{left_over:?}");
    }

    /// ADR-0086 step 2: a hub record of epoch 1, kept by the hub (checked elsewhere; here only what the connection does with it).
    fn keep_record(hub: &Hub) -> v1::HubRecord {
        let r = v1::HubRecord {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            epoch: 1,
            serial: 1,
            hub_name: "hub".into(),
            addresses: vec!["hub.local:7443".into()],
            ..Default::default()
        };
        hub.publish_hub_record(r.clone(), 1).unwrap();
        r
    }

    /// ADR-0086 step 2: a machine that keeps a hub record is offered the one in force as it connects; the `Welcome` says the hub's epoch.
    #[tokio::test]
    async fn a_node_that_keeps_a_record_is_offered_it_on_connecting() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let record = keep_record(&hub);
        let (mut node, link) = open_link(&hub, "n1", &[HUB_RECORD_CAPABILITY]).await;
        let offered = loop {
            let f = recv(&mut node).await;
            if f.stream_id != STREAM_COMMANDS {
                continue;
            }
            let req = v1::CommandRequest::decode(f.payload.as_slice()).unwrap();
            if let Some(command_request::Command::HubRecordOffer(o)) = req.command {
                break o.record;
            }
        };
        assert_eq!(offered, Some(record));
        drop(node);
        let _ = link.await;
        // A node without the capability is never sent one.
        let (mut plain, plain_link) = open_link(&hub, "n2", &[]).await;
        ping(&mut plain).await;
        drop(plain);
        let _ = plain_link.await;
    }

    /// t-6702: the hub asks a machine for its kinds as its link starts, so a kind's provider is known for pricing usage with no window
    /// having asked; the answer is kept for that machine only.
    #[tokio::test]
    async fn a_machines_kinds_are_asked_for_as_its_link_starts() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        // A machine that did not agree `agent.self_update.v1` is sent nothing it did not expect (control).
        let (mut plain, plain_link) = open_link(&hub, "n0", &[]).await;
        ping(&mut plain).await;
        drop(plain);
        let _ = plain_link.await;
        let (mut node, link) = open_link(
            &hub,
            "n1",
            &[agora_protocol::handshake::AGENT_SELF_UPDATE_V1],
        )
        .await;
        assert_eq!(hub.kind_providers().provider("n1", "shell"), None);
        let ask = loop {
            let f = recv(&mut node).await;
            if f.stream_id != STREAM_COMMANDS {
                continue;
            }
            break v1::CommandRequest::decode(f.payload.as_slice()).unwrap();
        };
        assert!(matches!(
            ask.command,
            Some(command_request::Command::AgentKinds(_))
        ));
        let answer = v1::CommandResponse {
            request_id: ask.request_id,
            result: Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::AgentKinds(v1::AgentKindsResult {
                    kinds: vec![v1::AgentKind {
                        kind: "shell".into(),
                        provider: "reseller".into(),
                        ..Default::default()
                    }],
                })),
            })),
        };
        node.send(&frame(STREAM_COMMANDS, 1, answer.encode_to_vec()))
            .await
            .unwrap();
        // The hub reads the answer on its own task: ping until it has (a pong follows every frame read before it).
        ping(&mut node).await;
        assert_eq!(
            hub.kind_providers().provider("n1", "shell").as_deref(),
            Some("reseller")
        );
        assert_eq!(hub.kind_providers().provider("n2", "shell"), None);
        drop(node);
        let _ = link.await;
    }

    /// ADR-0086 step 2: a machine that accepted a newer epoch than this hub's is refused with `hub.superseded`, written to the audit trail
    /// and the hub's settings; one at the hub's epoch is welcomed with it.
    #[tokio::test]
    async fn a_hub_behind_a_newer_epoch_refuses_the_node_and_says_so() {
        use crate::store::EventStore as _;
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        keep_record(&hub);
        let connect_with = |epoch: u64| {
            let hub = Arc::clone(&hub);
            async move {
                let (client, server) = tokio::io::duplex(8192);
                let serving = Arc::clone(&hub);
                let link = tokio::spawn(async move {
                    let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
                    serve_node(conn, "n1", &serving, &support()).await
                });
                let mut node = agora_protocol::ws::connect(client, "ws://localhost/")
                    .await
                    .unwrap();
                let hello = v1::Hello {
                    known_hub_epoch: epoch,
                    ..hello()
                };
                node.send(&frame(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
                    .await
                    .unwrap();
                (node, link)
            }
        };
        let (mut node, link) = connect_with(1).await;
        let welcome = recv(&mut node).await;
        assert_eq!(welcome.kind, kinds::WELCOME);
        assert_eq!(
            v1::Welcome::decode(welcome.payload.as_slice())
                .unwrap()
                .hub_epoch,
            1
        );
        drop(node);
        let _ = link.await;
        let (mut node, link) = connect_with(2).await;
        // No `Welcome`: the connection is closed with the code (read to its end so the close completes).
        let closed = tokio::time::timeout(Duration::from_secs(5), async {
            while let Ok(Some(f)) = node.recv().await {
                assert_ne!(f.kind, kinds::WELCOME, "a superseded hub welcomed the node");
            }
        })
        .await;
        assert!(closed.is_ok(), "the connection was not closed");
        drop(node);
        let ended = tokio::time::timeout(Duration::from_secs(5), link)
            .await
            .unwrap()
            .unwrap();
        match ended {
            Err(ServeError::Protocol(e)) => {
                assert_eq!(e.code, ErrorCode::HubSuperseded);
                assert_eq!(e.params.get("epoch"), Some(&"2".into()));
            }
            other => panic!("not refused: {other:?}"),
        }
        assert_eq!(
            hub.store()
                .setting(crate::hub_record::NEWER_EPOCH_CLAIM_KEY)
                .unwrap()
                .as_deref(),
            Some(&b"2 n1"[..])
        );
        let claimed = |hub: &Hub| {
            crate::audit::Audit::new(hub.store())
                .list(0, None, 1000)
                .unwrap()
                .into_iter()
                .filter(|r| r.action.starts_with("hub.newer_epoch_claimed"))
                .map(|r| (r.action, r.node))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            claimed(&hub),
            [(
                "hub.newer_epoch_claimed[epoch=2]".to_string(),
                "n1".to_string()
            )]
        );
        // A machine that keeps dialling with the same claim writes nothing more; another epoch or another machine does.
        for _ in 0..100 {
            hub.note_superseded("n1", 2, 9);
        }
        assert_eq!(claimed(&hub).len(), 1);
        hub.note_superseded("n1", 3, 9);
        hub.note_superseded("n2", 3, 9);
        assert_eq!(claimed(&hub).len(), 3);
        assert_eq!(
            hub.store()
                .setting(crate::hub_record::NEWER_EPOCH_CLAIM_KEY)
                .unwrap()
                .as_deref(),
            Some(&b"3 n2"[..])
        );
        // t-15158: two machines that keep dialling in turn write nothing more; one that says a new epoch each time writes one row a
        // minute, with the epoch it says then.
        for _ in 0..50 {
            hub.note_superseded("n1", 3, 9);
            hub.note_superseded("n2", 3, 9);
        }
        assert_eq!(claimed(&hub).len(), 3);
        for i in 0..121u64 {
            hub.note_superseded("n1", 10 + i, 60_009 + i * 1000);
        }
        let rows = claimed(&hub);
        let last: Vec<&str> = rows[3..].iter().map(|(a, _)| a.as_str()).collect();
        assert_eq!(rows.len(), 6);
        assert_eq!(
            last,
            [10, 70, 130].map(|e| format!("hub.newer_epoch_claimed[epoch={e}]"))
        );
    }

    /// ADR-0161 (the hub step), over real links: a link that agreed on `agent.activity.v1` sets its running agent's line (the node
    /// named by the link, not the body); on a link that did not agree the frame is ignored, as an unknown one; a garbled frame is
    /// dropped and the link goes on; the line goes with the link that set it.
    #[tokio::test]
    async fn an_agreed_link_carries_activity_lines_and_takes_them_away_when_it_ends() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let started = |node: &str| {
            v1::Event {
                producer_id: node.into(),
                seq: 2,
                at_ms: 2,
                body: Some(v1::event::Body::AgentStarted(v1::AgentStarted {
                    agent_id: "a".into(),
                    project_id: "p".into(),
                    node_id: node.into(),
                    worktree_id: "w".into(),
                    kind: "claude-acp".into(),
                    level: 2,
                    ..Default::default()
                })),
            }
            .encode_to_vec()
        };
        let activity = |path: &str| {
            frame(
                STREAM_EVENTS,
                kinds::AGENT_ACTIVITY,
                v1::AgentActivity {
                    agent_id: "a".into(),
                    node_id: "someone-else".into(),
                    tool_kind: v1::ToolKind::Edit as i32,
                    path: path.into(),
                    since_ms: 5,
                    ..Default::default()
                }
                .encode_to_vec(),
            )
        };
        let line_of = |key: &str| {
            hub.view().0.agents.get(key).and_then(|a| {
                a.activity
                    .as_ref()
                    .map(|(l, _)| (l.node_id.clone(), l.path.clone()))
            })
        };
        let mut links = Vec::new();
        for (node, caps) in [
            ("old", &[][..]),
            ("new", &[agora_protocol::handshake::AGENT_ACTIVITY_V1][..]),
        ] {
            let (mut link, task) = open_link(&hub, node, caps).await;
            link.send(&frame(STREAM_EVENTS, kinds::EVENT, online(node, 1)))
                .await
                .unwrap();
            link.send(&frame(STREAM_EVENTS, kinds::EVENT, started(node)))
                .await
                .unwrap();
            tokio::time::timeout(Duration::from_secs(5), async {
                while !hub
                    .view()
                    .0
                    .agents
                    .get(&format!("{node}/a"))
                    .is_some_and(|a| a.running)
                {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("the agent is started");
            link.send(&frame(
                STREAM_EVENTS,
                kinds::AGENT_ACTIVITY,
                vec![0xff, 0xff],
            ))
            .await
            .unwrap();
            link.send(&activity("src/lib.rs")).await.unwrap();
            // Frames are read in order: the pong says the line was taken (or ignored).
            ping(&mut link).await;
            links.push((link, task));
        }
        assert_eq!(
            line_of("old/a"),
            None,
            "a link that did not agree is ignored"
        );
        assert_eq!(line_of("new/a"), Some(("new".into(), "src/lib.rs".into())));
        // The link ends: its line goes with it, whatever the agent does meanwhile.
        let (link, task) = links.pop().unwrap();
        drop(link);
        let _ = tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the link ends");
        assert_eq!(line_of("new/a"), None);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod hub_record_tests {
    use super::*;
    use crate::devices::tests::Key;
    use crate::scope::Scope;
    use crate::users::{Access, Role};

    fn owner() -> Access {
        Access {
            role: Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        }
    }

    fn command(c: command_request::Command) -> v1::CommandRequest {
        v1::CommandRequest {
            request_id: "r".into(),
            command: Some(c),
            ..Default::default()
        }
    }

    fn answer(
        hub: &Hub,
        who: &Access,
        c: command_request::Command,
    ) -> Result<v1::CommandOk, v1::ErrorInfo> {
        match hub_record_command(hub, who, &command(c))
            .unwrap()
            .result
            .unwrap()
        {
            command_response::Result::Ok(ok) => Ok(ok),
            command_response::Result::Err(e) => Err(e),
        }
    }

    fn signed(key: &Key, device: &str, mut r: v1::HubRecord) -> v1::HubRecord {
        r.signer_device_id = device.into();
        r.signature = key.sign(&agora_protocol::hub_record::signed_message(&r));
        r
    }

    fn hub() -> Hub {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let ca = crate::ca::Ca::generate("test hub").unwrap();
        let pem = ca.cert_pem().to_string();
        hub.set_record_facts(Box::new(move || {
            Some(crate::hub_record::Facts {
                name: "blackview".into(),
                addresses: vec!["blackview.local:7443".into(), "192.168.1.20:7443".into()],
                ca_pem: pem.clone(),
            })
        }));
        hub
    }

    fn draft(hub: &Hub) -> v1::HubRecord {
        let Ok(v1::CommandOk {
            result: Some(command_ok::Result::HubRecordDraft(d)),
        }) = answer(
            hub,
            &owner(),
            command_request::Command::HubRecordDraft(v1::HubRecordDraft {}),
        )
        else {
            panic!("no draft")
        };
        d.record.unwrap()
    }

    /// Two of the owner's windows publish the next record at once, each signed for the same serial with other addresses: one is taken, the
    /// other refused as a conflict, and the record in force is the one taken. Both taken would leave machines on the one offered first
    /// (they refuse another record of the same serial) and the hub on the other.
    #[test]
    fn two_publishes_of_the_same_serial_at_once_take_only_one() {
        let hub = Arc::new(hub());
        let mine = Key::new();
        crate::devices::Devices::new(hub.store())
            .register("owner", &mine.register("browser-1", "Laptop", 1), 1)
            .unwrap();
        let publish = |hub: &Hub, r: v1::HubRecord| {
            answer(
                hub,
                &owner(),
                command_request::Command::HubRecordPublish(v1::HubRecordPublish {
                    record: Some(r),
                }),
            )
            .map(|_| ())
            .map_err(|e| e.code)
        };
        let one = signed(&mine, "browser-1", draft(&hub));
        let mut two = one.clone();
        two.addresses.truncate(1);
        let two = signed(&mine, "browser-1", two);
        let (done, finished) = std::sync::mpsc::channel();
        let (other, theirs) = (Arc::clone(&hub), two.clone());
        hub.set_between(Box::new(move || {
            std::thread::spawn(move || {
                let _ = done.send(publish(&other, theirs));
            });
            std::thread::sleep(Duration::from_millis(500));
        }));
        let first = publish(&hub, one.clone());
        let second = finished.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(
            [first, second],
            [Ok(()), Err("hub.record_conflict".to_string())]
        );
        assert_eq!(hub.hub_record(), Some(one));
    }

    /// ADR-0086 step 2: only the owner's full window drafts and publishes; the record is signed by one of the owner's own devices, not
    /// revoked, and offered to the nodes that keep one; a resend changes nothing; a window never offers one.
    #[tokio::test]
    async fn the_owner_publishes_a_record_signed_by_one_of_their_devices_and_nodes_are_offered_it()
    {
        use crate::router::ToNode;
        let hub = hub();
        let (_reg, mut routed) = hub
            .router()
            .register_with_capabilities("n1", vec![HUB_RECORD_CAPABILITY.into()]);
        let devices = crate::devices::Devices::new(hub.store());
        let mine = Key::new();
        devices
            .register("owner", &mine.register("browser-1", "Laptop", 1), 1)
            .unwrap();
        let theirs = Key::new();
        devices
            .register("eda", &theirs.register("browser-9", "Eda", 1), 1)
            .unwrap();
        // Members, viewers and a scoped owner window may not; a request aimed at a machine is refused; a window never offers one.
        for who in [
            Access {
                role: Role::Member,
                ..owner()
            },
            Access {
                role: Role::Viewer,
                ..owner()
            },
            Access {
                projects: Some(["n1/p".to_string()].into()),
                ..owner()
            },
        ] {
            let e = answer(
                &hub,
                &who,
                command_request::Command::HubRecordDraft(v1::HubRecordDraft {}),
            )
            .unwrap_err();
            assert_eq!(e.code, "auth.forbidden");
        }
        let aimed = v1::CommandRequest {
            target_node: "n1".into(),
            ..command(command_request::Command::HubRecordDraft(
                v1::HubRecordDraft {},
            ))
        };
        assert!(matches!(
            hub_record_command(&hub, &owner(), &aimed).unwrap().result,
            Some(command_response::Result::Err(e)) if e.code == "protocol.invalid_message"
        ));
        let d = draft(&hub);
        assert_eq!((d.epoch, d.serial), (1, 1));
        assert_eq!(d.group_id, hub.group_id().unwrap());
        assert!(d.signature.is_empty() && d.signer_device_id.is_empty());
        let offer = command_request::Command::HubRecordOffer(v1::HubRecordOffer {
            record: Some(signed(&mine, "browser-1", d.clone())),
        });
        assert_eq!(
            answer(&hub, &owner(), offer).unwrap_err().code,
            "auth.forbidden"
        );
        // Signed by another person's device, or by a device the owner does not have: untrusted; nothing kept or offered.
        for r in [
            signed(&theirs, "browser-9", d.clone()),
            signed(&mine, "browser-2", d.clone()),
        ] {
            let e = answer(
                &hub,
                &owner(),
                command_request::Command::HubRecordPublish(v1::HubRecordPublish {
                    record: Some(r),
                }),
            )
            .unwrap_err();
            assert_eq!(e.code, "hub.record_untrusted");
        }
        assert!(hub.hub_record().is_none());
        assert!(routed.try_recv().is_err());
        // The owner's own device: kept, and offered to the node that keeps records.
        let first = signed(&mine, "browser-1", d);
        answer(
            &hub,
            &owner(),
            command_request::Command::HubRecordPublish(v1::HubRecordPublish {
                record: Some(first.clone()),
            }),
        )
        .unwrap();
        assert_eq!(hub.hub_record(), Some(first.clone()));
        assert_eq!(hub.hub_epoch(), 1);
        let Some(ToNode::Command { request, .. }) = routed.recv().await else {
            panic!("no offer")
        };
        assert!(
            matches!(request.command, Some(command_request::Command::HubRecordOffer(o)) if o.record == Some(first.clone()))
        );
        // The same record again: nothing new, nothing offered.
        answer(
            &hub,
            &owner(),
            command_request::Command::HubRecordPublish(v1::HubRecordPublish {
                record: Some(first.clone()),
            }),
        )
        .unwrap();
        assert!(routed.try_recv().is_err());
        // The next draft chains to it; once the device is revoked nothing new from it is taken.
        let next = draft(&hub);
        assert_eq!((next.epoch, next.serial), (1, 2));
        assert_eq!(
            next.previous_record_hash,
            crate::hub_record::record_hash(&first)
        );
        hub.store()
            .lock()
            .unwrap()
            .execute(
                "UPDATE user_devices SET revoked_ms = 5 WHERE device_id = 'browser-1'",
                [],
            )
            .unwrap();
        let e = answer(
            &hub,
            &owner(),
            command_request::Command::HubRecordPublish(v1::HubRecordPublish {
                record: Some(signed(&mine, "browser-1", next)),
            }),
        )
        .unwrap_err();
        assert_eq!(e.code, "hub.record_untrusted");
        assert_eq!(hub.hub_record(), Some(first));
        // The publishes were written to the audit trail.
        let rows = crate::audit::Audit::new(hub.store())
            .list(0, None, 100)
            .unwrap();
        assert!(rows
            .iter()
            .any(|r| r.action == "hub.record_publish" && r.outcome == "ok"));
        assert!(rows
            .iter()
            .any(|r| r.action == "hub.record_publish" && r.outcome == "hub.record_untrusted"));
    }

    /// ADR-0086 step 2: the record names internal addresses: it is in the owner's full snapshot and stream only; a viewer's snapshot, a
    /// member's or scoped window's cut and every non-owner stream leave it out. A rebuilt view holds it again.
    #[test]
    fn the_record_reaches_the_owners_full_window_only() {
        let hub = hub();
        let r = v1::HubRecord {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            epoch: 1,
            serial: 1,
            addresses: vec!["192.168.1.20:7443".into()],
            ..Default::default()
        };
        hub.publish_hub_record(r.clone(), 1).unwrap();
        let (view, pos) = hub.view();
        assert_eq!(
            snapshot_for_client(&view, pos, true).hub_record,
            Some(r.clone())
        );
        assert_eq!(snapshot_for_client(&view, pos, false).hub_record, None);
        let scope = Scope::from_view(["n1/p".into()].into(), &view);
        assert_eq!(snapshot_of(&scope.filter_view(&view), pos).hub_record, None);
        let published = v1::Event {
            producer_id: crate::ca::RESERVED_HUB_ID.into(),
            body: Some(v1::event::Body::HubRecordPublished(
                v1::HubRecordPublished {
                    record: Some(r.clone()),
                },
            )),
            ..Default::default()
        };
        assert!(owner_window_only(&published));
        let mut member = Scope::from_view(["n1/p".into()].into(), &view);
        assert!(!member.admit(&published));
        // A node cannot write one (it is the hub's own fact).
        assert!(crate::projection::named_node(published.body.as_ref().unwrap()).is_err());
        // Rebuilt from the log.
        let mut rebuilt = crate::projection::View::default();
        rebuilt.apply(&published);
        assert_eq!(rebuilt.hub_record, Some(r));
    }

    /// ADR-0174 decision 3: the machines refusing the hub's shared team are on that team in the owner's full snapshot only; a viewer's
    /// snapshot, a member's or scoped cut and every non-owner stream leave them out, and a node cannot write the event.
    #[test]
    fn a_machines_refusal_reaches_the_owners_full_window_only() {
        let hub_event = |seq: u64, body| v1::Event {
            producer_id: crate::ca::RESERVED_HUB_ID.into(),
            seq,
            at_ms: 100 + seq,
            body: Some(body),
        };
        let mut view = crate::projection::View::default();
        view.apply(&hub_event(
            1,
            v1::event::Body::TeamChanged(v1::TeamChanged {
                project_id: "github.com/acme/shop".into(),
                team_version: 3,
                full: true,
                upserted: vec![v1::TeamMember {
                    agent: Some(v1::TeamAgentIdentity {
                        node_id: "n1".into(),
                        agent_id: "agent-1".into(),
                        first_run_id: vec![1; 16],
                    }),
                    role: v1::TeamRole::Leader as i32,
                    bound_run_id: Vec::new(),
                }],
                ..Default::default()
            }),
        ));
        let refused = |seq: u64, node: &str, cleared: bool| {
            hub_event(
                seq,
                v1::event::Body::TeamStatementRefused(v1::TeamStatementRefused {
                    project_id: "github.com/acme/shop".into(),
                    node_id: node.into(),
                    kept_version: 5,
                    hub_version: 3,
                    cleared,
                }),
            )
        };
        view.apply(&refused(2, "n2", false));
        view.apply(&refused(3, "n1", false));
        let refused_by = |snapshot: &v1::Snapshot| {
            snapshot
                .team
                .iter()
                .find(|t| {
                    t.project_id == "github.com/acme/shop" && t.local_board_node_id.is_empty()
                })
                .expect("the shared team")
                .refused_by
                .iter()
                .map(|r| (r.node_id.clone(), r.kept_version, r.hub_version, r.since_ms))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            refused_by(&snapshot_for_client(&view, 3, true)),
            [("n1".to_string(), 5, 3, 103), ("n2".to_string(), 5, 3, 102)]
        );
        assert!(refused_by(&snapshot_for_client(&view, 3, false)).is_empty());
        let scope = Scope::from_view(["n1/github.com/acme/shop".into()].into(), &view);
        let cut = scope.filter_view(&view);
        assert!(cut.team_refusals.is_empty());
        assert!(snapshot_of(&cut, 3)
            .team
            .iter()
            .all(|t| t.refused_by.is_empty()));
        let event = refused(4, "n2", true);
        assert!(owner_window_only(&event));
        let mut member = Scope::from_view(["n1/github.com/acme/shop".into()].into(), &view);
        assert!(!member.admit(&event));
        assert!(crate::projection::named_node(event.body.as_ref().unwrap()).is_err());
        // Cleared: the machine is gone from the team's list.
        view.apply(&event);
        assert_eq!(
            refused_by(&snapshot_for_client(&view, 4, true)),
            [("n1".to_string(), 5, 3, 103)]
        );
    }
}

#[cfg(test)]
mod audit_cleanup_tests {
    use super::*;

    /// Codex review of #883: a board answer too big for one frame (a large board's whole `task_list`) becomes a tool error instead of a
    /// frame that would end the node's connection.
    #[test]
    fn a_board_answer_too_big_for_a_frame_becomes_a_tool_error() {
        let small = "[]".to_string();
        assert_eq!(bounded_board_result(small.clone(), false), (small, false));
        let (text, is_error) = bounded_board_result("x".repeat(MAX_BOARD_RESULT + 1), false);
        assert!(is_error);
        assert!(text.len() < 1024, "{}", text.len());
        assert!(text.contains("mesh.body_too_large"), "{text}");
        let ok = "y".repeat(MAX_BOARD_RESULT);
        assert_eq!(bounded_board_result(ok.clone(), false), (ok, false));
    }

    /// Review F7: the audit text is bounded in count and in the length of each entry, with a mark, and the request is not touched.
    #[test]
    fn the_audit_text_of_a_launch_is_bounded_and_marked() {
        let many = |n: usize, id: &str, value: &str| v1::CommandRequest {
            command: Some(command_request::Command::AgentLaunch(v1::AgentLaunch {
                settings: (0..n)
                    .map(|_| v1::LaunchSetting {
                        id: id.into(),
                        value: value.into(),
                    })
                    .collect(),
                ..Default::default()
            })),
            ..Default::default()
        };
        let req = many(40, &"i".repeat(500), &"\u{e9}".repeat(300));
        let text = audit_action(&req);
        assert!(text.len() < 16 * (2 * 129 + 3) + 64, "{}", text.len());
        assert!(text.contains(&format!("{}~=", "i".repeat(128))), "{text}");
        assert!(text.ends_with(",+24]"), "{text}");
        assert_eq!(text.matches('~').count(), 32, "{text}");
        // Nothing of the request itself was cut.
        let Some(command_request::Command::AgentLaunch(a)) = &req.command else {
            unreachable!()
        };
        assert_eq!((a.settings.len(), a.settings[0].id.len()), (40, 500));
        // A small one is written as it is.
        assert_eq!(audit_action(&many(1, "model", "x")), "AgentLaunch[model=x]");
        // ADR-0134 decision 4 (M3.10): the account a launch chose, after the rest.
        let mut with_account = many(1, "model", "x");
        if let Some(command_request::Command::AgentLaunch(a)) = &mut with_account.command {
            a.account_id = "acct-0123456789abcdef".into();
        }
        assert_eq!(
            audit_action(&with_account),
            "AgentLaunch[model=x,account=acct-0123456789abcdef]"
        );
        // ADR-0154: the conversation it picked, last.
        if let Some(command_request::Command::AgentLaunch(a)) = &mut with_account.command {
            a.resume_session_id = "0f3c2a9e-1b2d-4c5e-8f00-123456789abc".into();
        }
        assert_eq!(
            audit_action(&with_account),
            "AgentLaunch[model=x,account=acct-0123456789abcdef,session=0f3c2a9e-1b2d-4c5e-8f00-123456789abc]"
        );
    }

    /// ADR-0163 Amendment A decision 7: a person's Mark done and Send to review name the move and the task in the audit row; any other
    /// board edit is written as before.
    #[test]
    fn a_persons_move_names_itself_and_its_task_in_the_audit() {
        let edit = |edit| v1::CommandRequest {
            command: Some(command_request::Command::BoardEdit(v1::BoardEdit {
                project_id: "p".into(),
                edit: Some(edit),
            })),
            ..Default::default()
        };
        let finish = |target: v1::TaskFinishTarget| {
            edit(v1::board_edit::Edit::Finish(v1::BoardTaskFinish {
                task_id: "t-5".into(),
                target: target as i32,
                ..Default::default()
            }))
        };
        assert_eq!(
            audit_action(&finish(v1::TaskFinishTarget::Done)),
            "BoardEdit[mark_done,task=t-5]"
        );
        assert_eq!(
            audit_action(&finish(v1::TaskFinishTarget::Review)),
            "BoardEdit[send_to_review,task=t-5]"
        );
        assert_eq!(
            audit_action(&edit(v1::board_edit::Edit::Reopen(v1::BoardTaskReopen {
                task_id: "t-5".into(),
                stage: 0,
            }))),
            "BoardEdit"
        );
    }

    #[tokio::test]
    async fn a_window_that_disconnects_can_still_have_its_approval_decision_audited(
    ) -> Result<(), crate::store::StoreError> {
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory()?)?;
        let mut view = View::default();
        view.apply(&v1::Event {
            producer_id: "machine".into(),
            body: Some(v1::event::Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "ask".into(),
                agent_id: "agent".into(),
                action: "read_file".into(),
                ..Default::default()
            })),
            ..Default::default()
        });
        let cmd = command_request::Command::ApprovalResolve(v1::ApprovalResolve {
            approval_id: "ask".into(),
            signer_device_id: "device".into(),
            ..Default::default()
        });
        let target = crate::audit::Target::for_command("machine", Some(&cmd), &view);
        let audit = crate::audit::Audit::new(hub.store());
        let id = audit.record_target("abc123", 10, "eda", "ApprovalResolve", "sent", &target)?;
        let (send, reply) = tokio::sync::oneshot::channel();
        assert!(send
            .send(v1::CommandResponse {
                result: Some(command_response::Result::Ok(v1::CommandOk::default())),
                ..Default::default()
            })
            .is_ok());
        finish_unanswered(
            &hub,
            vec![Inflight {
                client_request_id: String::new(),
                node: "machine".into(),
                relay: None,
                audit: Record::Sent(id),
                fresh_command: true,
                approval_decision: target.approval_decision,
                reply,
                answered: None,
                deadline: tokio::time::Instant::now() + Duration::from_secs(1),
                confined: None,
                dispatch_ref: None,
                starter: None,
                clone_session: None,
                quota_word: None,
                github_prepare: None,
                rollup: None,
                grant_check: None,
                image_read: false,
            }],
        )
        .await;
        let entries = audit.list(0, None, 10)?;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].outcome, "ok");
        assert_eq!(entries[1].action, "approval.decision.read");
        assert_eq!(entries[1].outcome, "denied");
        assert_eq!(entries[1].who, "eda");
        Ok(())
    }

    /// ADR-0086 section 2 (t-947 4d-3): a person's approval decision is written to the audit when the machine answers, and the answer
    /// reaches the window once a standby holds it (here held back until the standby's position and flush say so).
    #[tokio::test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    async fn an_approval_decision_is_confirmed_once_a_standby_holds_it() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let mut view = View::default();
        view.apply(&v1::Event {
            producer_id: "machine".into(),
            body: Some(v1::event::Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "ask".into(),
                agent_id: "agent".into(),
                action: "read_file".into(),
                ..Default::default()
            })),
            ..Default::default()
        });
        let cmd = command_request::Command::ApprovalResolve(v1::ApprovalResolve {
            approval_id: "ask".into(),
            signer_device_id: "device".into(),
            ..Default::default()
        });
        let target = crate::audit::Target::for_command("machine", Some(&cmd), &view);
        let audit = crate::audit::Audit::new(hub.store());
        let id = audit
            .record_target("abc123", 10, "eda", "ApprovalResolve", "sent", &target)
            .unwrap();
        let (send, reply) = tokio::sync::oneshot::channel();
        assert!(send
            .send(v1::CommandResponse {
                result: Some(command_response::Result::Ok(v1::CommandOk::default())),
                ..Default::default()
            })
            .is_ok());
        hub.replication().hold_for_test(
            "laptop",
            Some(crate::server::replica::Held { pos: 0, flushed: 0 }),
        );
        let mut inflight = vec![Inflight {
            client_request_id: "decided".into(),
            node: "machine".into(),
            relay: None,
            audit: Record::Sent(id),
            fresh_command: true,
            approval_decision: target.approval_decision,
            reply,
            answered: None,
            deadline: tokio::time::Instant::now() + Duration::from_secs(5),
            confined: None,
            dispatch_ref: None,
            starter: None,
            clone_session: None,
            quota_word: None,
            github_prepare: None,
            rollup: None,
            grant_check: None,
            image_read: false,
        }];
        let (client, server) = tokio::io::duplex(64 * 1024);
        let accepting = tokio::spawn(async move {
            agora_protocol::ws::accept_with_token(server)
                .await
                .unwrap()
                .0
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let mut conn = accepting.await.unwrap();
        let access = || None;
        answer_ready(&mut conn, &mut inflight, &hub, None, &access)
            .await
            .unwrap();
        // The decision is in the audit already; its answer waits.
        assert_eq!(audit.list(0, None, 10).unwrap()[0].outcome, "ok");
        assert_eq!(inflight.len(), 1, "held for the standby");
        assert!(
            tokio::time::timeout(Duration::from_millis(200), window.recv())
                .await
                .is_err(),
            "not before the standby holds it"
        );
        hub.replication().hold_for_test(
            "laptop",
            Some(crate::server::replica::Held {
                pos: u64::MAX >> 1,
                flushed: u64::MAX,
            }),
        );
        tokio::time::timeout(Duration::from_secs(3), an_answer(&mut inflight))
            .await
            .expect("the held answer");
        answer_ready(&mut conn, &mut inflight, &hub, None, &access)
            .await
            .unwrap();
        let f = tokio::time::timeout(Duration::from_secs(2), window.recv())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let r = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
        assert_eq!(r.request_id, "decided");
        assert!(inflight.is_empty());
    }

    /// t-6622 (t-6485's follow-up): a member's read of a card on a machine's own board is answered only while they still hold that
    /// project there. A grant revoked while the read was in flight rebuilds the window's scope without it; the answer that arrives then
    /// is refused (`auth.forbidden`), as a folder answer outside the scope is.
    #[tokio::test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    async fn a_card_read_answered_after_its_project_grant_is_revoked_is_refused() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let view = View::default();
        let (client, server) = tokio::io::duplex(64 * 1024);
        let accepting = tokio::spawn(async move {
            agora_protocol::ws::accept_with_token(server)
                .await
                .unwrap()
                .0
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let mut conn = accepting.await.unwrap();
        let access = || None;
        // Held, and revoked: the member's scope before and after the read's answer.
        let held = crate::scope::Scope::from_view(["n1/p".into()].into(), &view);
        let revoked = crate::scope::Scope::from_view(["n1/other".into()].into(), &view);
        for (scope, ok) in [(&held, true), (&revoked, false)] {
            let (send, reply) = tokio::sync::oneshot::channel();
            assert!(send
                .send(v1::CommandResponse {
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(v1::command_ok::Result::TaskRead(v1::TaskReadResult {
                            detail: "the card's text".into(),
                            ..Default::default()
                        })),
                    })),
                    ..Default::default()
                })
                .is_ok());
            let mut inflight = vec![Inflight {
                client_request_id: "read".into(),
                node: "n1".into(),
                relay: None,
                audit: Record::None,
                fresh_command: true,
                approval_decision: None,
                reply,
                answered: None,
                deadline: tokio::time::Instant::now() + Duration::from_secs(5),
                confined: Some(super::commands::Confined::read("TaskRead", "p")),
                dispatch_ref: None,
                starter: None,
                clone_session: None,
                quota_word: None,
                github_prepare: None,
                rollup: None,
                grant_check: None,
                image_read: false,
            }];
            answer_ready(&mut conn, &mut inflight, &hub, Some(scope), &access)
                .await
                .unwrap();
            let f = tokio::time::timeout(Duration::from_secs(2), window.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let r = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
            match r.result {
                Some(command_response::Result::Ok(_)) => assert!(
                    ok,
                    "the card reached a member who no longer holds its project"
                ),
                Some(command_response::Result::Err(e)) => {
                    assert!(!ok, "{e:?}");
                    assert_eq!(e.code, "auth.forbidden");
                }
                None => panic!("no answer"),
            }
        }
    }

    /// ADR-0210: the answer to a pause names the person, as its events do, and reaches a member cut to what they see.
    #[tokio::test]
    #[allow(clippy::unwrap_used)]
    async fn a_pauses_answer_names_a_person_to_the_owner_and_nobody_to_a_member() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let device = "INSERT INTO user_devices (device_id, user_id, name, public_key, created_ms, last_used_ms, revoked_ms)
                     VALUES ('phone', 'eda', 'Phone', x'01', 1, 1, 0)";
        hub.store().lock().unwrap().execute(device, []).unwrap();
        let (client, server) = tokio::io::duplex(1 << 16);
        let accepting = tokio::spawn(async move {
            let accepted = agora_protocol::ws::accept_with_token(server).await;
            accepted.unwrap().0
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let mut conn = accepting.await.unwrap();
        let view = crate::projection::View::default();
        let held = crate::scope::Scope::from_view(["n1/p".into()].into(), &view);
        let pause = |person: &str| v1::AgentsPauseChanged {
            pause_id: "p-1".into(),
            project_id: "p".into(),
            person_id: person.into(),
            ..Default::default()
        };
        for (scope, person) in [(None, "eda"), (Some(&held), "")] {
            let (send, reply) = tokio::sync::oneshot::channel();
            let ok = v1::CommandOk {
                result: Some(v1::command_ok::Result::AgentsPause(pause("phone"))),
            };
            let answer = v1::CommandResponse {
                result: Some(command_response::Result::Ok(ok)),
                ..Default::default()
            };
            assert!(send.send(answer).is_ok());
            let mut inflight = vec![Inflight {
                client_request_id: "pause".into(),
                node: "n1".into(),
                relay: None,
                audit: Record::None,
                fresh_command: true,
                approval_decision: None,
                reply,
                answered: None,
                deadline: tokio::time::Instant::now() + Duration::from_secs(5),
                confined: scope.map(|_| super::commands::Confined::read("AgentsPause", "p")),
                dispatch_ref: None,
                starter: None,
                clone_session: None,
                quota_word: None,
                github_prepare: None,
                rollup: None,
                grant_check: None,
                image_read: false,
            }];
            answer_ready(&mut conn, &mut inflight, &hub, scope, &|| None)
                .await
                .unwrap();
            let f = tokio::time::timeout(Duration::from_secs(2), window.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let r = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
            let Some(command_response::Result::Ok(ok)) = r.result else {
                panic!("{r:?}")
            };
            let shown = v1::command_ok::Result::AgentsPause(pause(person));
            assert_eq!(ok.result, Some(shown));
        }
    }

    #[tokio::test]
    async fn an_older_command_must_time_out_while_cleanup_waits_for_a_newer_one(
    ) -> Result<(), crate::store::StoreError> {
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory()?)?;
        let audit = crate::audit::Audit::new(hub.store());
        let older_id = audit.record(0, "owner", "AgentList", "n", "sent")?;
        let newer_id = audit.record(1, "owner", "AgentList", "n", "sent")?;
        let now = tokio::time::Instant::now();
        let older_deadline = now + Duration::from_millis(10);
        let (older_send, older_reply) = tokio::sync::oneshot::channel();
        let (newer_send, newer_reply) = tokio::sync::oneshot::channel();
        let pending = |audit, reply, deadline| Inflight {
            client_request_id: String::new(),
            node: "n".into(),
            relay: None,
            audit: Record::Sent(audit),
            fresh_command: true,
            approval_decision: None,
            reply,
            answered: None,
            deadline,
            confined: None,
            dispatch_ref: None,
            starter: None,
            clone_session: None,
            quota_word: None,
            github_prepare: None,
            rollup: None,
            grant_check: None,
            image_read: false,
        };
        // The newer request listed in front of an older pending one (as answer_ready's swap_remove once left them, and as a held answer
        // with a later deadline can still be).
        let inflight = vec![
            pending(newer_id, newer_reply, now + Duration::from_secs(1)),
            pending(older_id, older_reply, older_deadline),
        ];
        let send_late = async {
            tokio::time::sleep_until(older_deadline + Duration::from_millis(50)).await;
            assert!(tokio::time::Instant::now() > older_deadline);
            let ok = || v1::CommandResponse {
                request_id: String::new(),
                result: Some(command_response::Result::Ok(v1::CommandOk::default())),
            };
            let _ = older_send.send(ok());
            let _ = newer_send.send(ok());
        };
        // Poll cleanup first even if a busy test runner wakes after both timers: the timely timeout must precede the late reply.
        tokio::join!(biased; finish_unanswered(&hub, inflight), send_late);
        assert_eq!(audit.outcome(newer_id).as_deref(), Some("ok"));
        assert_eq!(audit.outcome(older_id).as_deref(), Some("node.timeout"));
        Ok(())
    }

    /// Answers that are ready together leave in the order their commands came (agent-188's e2e saw a burst of `terminal.input`
    /// answers reach the window as a, c, b: a ready answer was taken out with `swap_remove`, which moved the newest in front).
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    #[tokio::test]
    async fn answers_ready_together_leave_in_the_order_their_commands_came() {
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let ids = ["a", "b", "c", "d", "e"];
        let mut inflight = Vec::new();
        for id in ids {
            let (send, reply) = tokio::sync::oneshot::channel();
            assert!(send
                .send(v1::CommandResponse {
                    request_id: String::new(),
                    result: Some(command_response::Result::Ok(v1::CommandOk::default())),
                })
                .is_ok());
            inflight.push(Inflight {
                client_request_id: id.into(),
                node: "n".into(),
                relay: None,
                audit: Record::None,
                fresh_command: false,
                approval_decision: None,
                reply,
                answered: None,
                deadline: tokio::time::Instant::now() + Duration::from_secs(5),
                confined: None,
                dispatch_ref: None,
                starter: None,
                clone_session: None,
                quota_word: None,
                github_prepare: None,
                rollup: None,
                grant_check: None,
                image_read: false,
            });
        }
        let (client, server) = tokio::io::duplex(64 * 1024);
        let accepting = tokio::spawn(async move {
            agora_protocol::ws::accept_with_token(server)
                .await
                .unwrap()
                .0
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let mut conn = accepting.await.unwrap();
        let access = || None;
        answer_ready(&mut conn, &mut inflight, &hub, None, &access)
            .await
            .unwrap();
        assert!(inflight.is_empty());
        let mut got = Vec::new();
        for _ in ids {
            let f = tokio::time::timeout(Duration::from_secs(2), window.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            got.push(
                v1::CommandResponse::decode(f.payload.as_slice())
                    .unwrap()
                    .request_id,
            );
        }
        assert_eq!(got, ids);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod opening_tests {
    use super::*;
    use agora_protocol::frame::{kinds, STREAM_EVENTS};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    const OPENING: Duration = Duration::from_millis(300);
    const BOUND: Duration = Duration::from_secs(5);

    struct Tokens;
    impl ClientAuth for Tokens {
        fn check(&self, token: &str) -> bool {
            token == "good-token"
        }
    }

    async fn serve() -> std::net::SocketAddr {
        let state = Arc::new(ServerState {
            hub: Arc::new(
                crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap())
                    .unwrap(),
            ),
            support: Support {
                generations: vec![1],
                capabilities: vec![],
                required: vec![],
            },
            ca: None,
            lockout: Arc::new(crate::enroll::Lockout::new()),
            auth: Box::new(Tokens),
            assets: None,
            sessions: None,
        });
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = l.accept().await {
                let st = Arc::clone(&state);
                tokio::spawn(async move {
                    let _ = handle_within(&st, tcp, None, None, OPENING).await;
                });
            }
        });
        addr
    }

    async fn ended(mut s: TcpStream) -> bool {
        let mut buf = [0u8; 64];
        matches!(
            tokio::time::timeout(BOUND, s.read(&mut buf)).await,
            Ok(Ok(0)) | Ok(Err(_))
        )
    }

    /// Audit F880: a peer that opens a connection and then says nothing, or drips its request head a byte at a time, was held
    /// with no deadline; now each step of the opening has one. A client that is prompt keeps its conversation past it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stalled_opening_is_dropped_and_a_prompt_client_is_kept() {
        let addr = serve().await;
        assert!(ended(TcpStream::connect(addr).await.unwrap()).await);
        let s = TcpStream::connect(addr).await.unwrap();
        let mut ws = agora_protocol::ws::connect(s, &format!("ws://{addr}/"))
            .await
            .unwrap();
        assert!(matches!(
            tokio::time::timeout(BOUND, ws.recv()).await,
            Ok(Ok(None)) | Ok(Err(_))
        ));
        let (mut r, mut w) = TcpStream::connect(addr).await.unwrap().into_split();
        let drip = tokio::spawn(async move {
            for byte in
                b"GET / HTTP/1.1\r\nHost: a-name-long-enough-to-outlast-the-deadline-xxxxxxxx"
            {
                if w.write_all(&[*byte]).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        let mut buf = [0u8; 64];
        assert!(matches!(
            tokio::time::timeout(BOUND, r.read(&mut buf)).await,
            Ok(Ok(0)) | Ok(Err(_))
        ));
        assert!(!drip.is_finished());
        drip.abort();

        let s = TcpStream::connect(addr).await.unwrap();
        let mut good =
            agora_protocol::ws::connect_with_token(s, &format!("ws://{addr}/"), "good-token")
                .await
                .unwrap();
        good.send(&agora_protocol::Frame {
            stream_id: STREAM_EVENTS,
            kind: kinds::SUBSCRIBE,
            seq: None,
            payload: v1::Subscribe::default().encode_to_vec(),
        })
        .await
        .unwrap();
        // ADR-0106: the role first, then the snapshot.
        let welcome = tokio::time::timeout(BOUND, good.recv()).await;
        assert!(matches!(welcome, Ok(Ok(Some(f))) if f.kind == kinds::WELCOME));
        let snap = tokio::time::timeout(BOUND, good.recv()).await;
        assert!(matches!(snap, Ok(Ok(Some(f))) if f.kind == kinds::SNAPSHOT));
        assert!(tokio::time::timeout(OPENING * 4, good.recv())
            .await
            .is_err());
    }

    #[tokio::test]
    async fn finish_unanswered_uses_already_polled_answer_without_repolling_oneshot() {
        let store = SqliteStore::open_in_memory().unwrap();
        let hub = Hub::open(store).unwrap();
        let audit = crate::audit::Audit::new(hub.store());
        let audit_id = audit
            .record(1, "owner", "command.ping", "node-1", "sent")
            .unwrap();
        let (tx, mut rx) = tokio::sync::oneshot::channel::<v1::CommandResponse>();
        let resp = v1::CommandResponse {
            request_id: "r1".into(),
            result: None,
        };
        tx.send(resp).unwrap();
        let polled = rx.try_recv().map_err(|_| unreachable!());
        let item = Inflight {
            client_request_id: "r1".into(),
            node: "node-1".into(),
            relay: None,
            reply: rx,
            answered: Some(polled),
            deadline: tokio::time::Instant::now() + Duration::from_secs(5),
            audit: Record::Sent(audit_id),
            fresh_command: false,
            approval_decision: None,
            confined: None,
            dispatch_ref: None,
            starter: None,
            clone_session: None,
            quota_word: None,
            github_prepare: None,
            rollup: None,
            grant_check: None,
            image_read: false,
        };
        finish_unanswered(&hub, vec![item]).await;
        // The answer taken off the channel already is the outcome; awaiting the spent channel again would record `node.offline`.
        assert_eq!(
            crate::audit::Audit::new(hub.store())
                .outcome(audit_id)
                .as_deref(),
            Some("ok")
        );
    }

    #[test]
    fn f345_cert_not_after_ms_saturating_and_parsed() {
        assert_eq!(cert_not_after_ms("not a cert", u64::MAX - 5, 100), u64::MAX);
        assert_eq!(cert_not_after_ms("not a cert", 1_000, 5_000), 6_000);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod github_access_tests {
    use super::*;

    #[tokio::test]
    async fn github_investigation_forbids_members_and_scoped_owners_before_board_work() {
        use crate::users::{Access, Role};
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let project_id = "github.com/owner/repo#root";
        let request = v1::CommandRequest {
            command: Some(command_request::Command::ProjectGithubInvestigate(
                v1::ProjectGitHubInvestigate {
                    project_id: project_id.into(),
                    repository_id: 14,
                    kind: v1::GitHubItemKind::Issue.into(),
                    number: 1,
                },
            )),
            ..Default::default()
        };
        for (role, projects) in [
            (Role::Member, None),
            (Role::Owner, Some([format!("n/{project_id}")].into())),
        ] {
            let who = Access {
                role,
                user: "user".into(),
                projects,
                session: String::new(),
                session_key: None,
            };
            let result = settings::github_project_command(&hub, &who, &request)
                .await
                .unwrap()
                .result;
            assert!(
                matches!(result, Some(command_response::Result::Err(e)) if e.code == "auth.forbidden")
            );
        }
        assert!(hub.view().0.tasks.is_empty());
        assert!(hub
            .store()
            .settings_with_prefix("github.investigation.")
            .unwrap()
            .is_empty());
    }

    fn hub_with_test_github_binding() -> Hub {
        hub_with_github_binding(false)
    }

    /// ADR-0172: `read_only` is a binding through the machine's own `gh` login.
    fn hub_with_github_binding(read_only: bool) -> Hub {
        use v1::event::Body;
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let support = Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let mut session = crate::session::NodeSession::new(hub.store(), "n", &support);
        session
            .hello(
                &v1::Hello {
                    role: v1::Role::Node.into(),
                    protocol_generations: vec![1],
                    ..Default::default()
                },
                0,
            )
            .unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        let events = [
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n".into(),
                ..Default::default()
            }),
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: "n".into(),
                project_id: "github.com/owner/repo#root".into(),
                path: "/work".into(),
            }),
            Body::GithubStateReported(v1::GitHubStateReported {
                project_id: "github.com/owner/repo#root".into(),
                repository_id: 14,
                repository: "owner/repo".into(),
                state: v1::GitHubPollState::Current.into(),
                checked_at_ms: 20,
                issues: vec![v1::GitHubItem {
                    number: 1,
                    title: "Private issue".into(),
                    ..Default::default()
                }],
                read_only,
                ..Default::default()
            }),
        ];
        for (index, body) in events.into_iter().enumerate() {
            hub.ingest(
                &mut session,
                &v1::Event {
                    producer_id: "n".into(),
                    seq: index as u64 + 1,
                    body: Some(body),
                    ..Default::default()
                }
                .encode_to_vec(),
            )
            .unwrap();
        }
        hub
    }

    #[tokio::test]
    async fn github_prepare_checks_the_exact_routed_draft_and_current_owner() {
        use crate::router::ToNode;
        use crate::users::{Access, Role};
        let hub = hub_with_test_github_binding();
        let (_registration, mut routed) = hub.router().register_with_capabilities(
            "n",
            vec![agora_protocol::handshake::GITHUB_ACTION_PREPARE_V1.into()],
        );
        let owner = Access {
            role: Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        };
        let scope = v1::ProjectGitHubDrafts {
            project_id: "github.com/owner/repo#root".into(),
            repository_id: 14,
            binding_node_id: "n".into(),
            change: Some(v1::project_git_hub_drafts::Change::Create(
                v1::GitHubActionDraftInput {
                    kind: v1::GitHubItemKind::Issue.into(),
                    number: 1,
                    operation: v1::GitHubActionOperation::IssueComment.into(),
                    text: "Exact comment".into(),
                },
            )),
        };
        let draft_id = hub.github_drafts(&scope).unwrap().drafts[0]
            .draft_id
            .clone();
        let prepare = v1::ProjectGitHubActionPrepare {
            project_id: scope.project_id.clone(),
            repository_id: 14,
            binding_node_id: "n".into(),
            draft_id: draft_id.clone(),
        };
        let envelope = v1::CommandRequest {
            command: Some(command_request::Command::ProjectGithubActionPrepare(
                prepare.clone(),
            )),
            ..Default::default()
        };
        let viewer = Access {
            role: Role::Viewer,
            ..owner.clone()
        };
        assert!(
            matches!(github_prepare::command(&hub, &viewer, &envelope, &prepare, 0), Err(e) if e.code == ErrorCode::AuthForbidden)
        );
        assert!(routed.try_recv().is_err());
        let pending = github_prepare::command(&hub, &owner, &envelope, &prepare, 0)
            .unwrap()
            .github_prepare
            .unwrap();
        let Some(ToNode::Command { request, .. }) = routed.recv().await else {
            panic!("expected a routed preparation")
        };
        let Some(command_request::Command::GithubActionPrepare(forwarded)) = request.command else {
            panic!("expected a machine-only command")
        };
        assert_eq!(forwarded.input.as_ref().unwrap().text, "Exact comment");
        let action = v1::GitHubPreparedAction {
            project_id: forwarded.project_id,
            repository_id: 14,
            draft_id: draft_id.clone(),
            node_id: "n".into(),
            input: forwarded.input,
            action_id: vec![1; 16],
            binding_revision: vec![2; 32],
            repository: "owner/repo".into(),
            app_id: 3,
            provider_revision: "OPEN@2026-12-01T00:00:00Z".into(),
            expires_at_ms: 4,
            can_execute: false,
            receipt_suffix: String::new(),
        };
        let wrap = |action| v1::CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::GithubPreparedAction(action)),
            })),
            ..Default::default()
        };
        assert!(pending
            .verify(&hub, Some(&owner), &wrap(action.clone()))
            .is_ok());
        assert_eq!(
            pending
                .verify(&hub, Some(&viewer), &wrap(action.clone()))
                .unwrap_err()
                .code,
            ErrorCode::AuthForbidden
        );
        let mut altered = action.clone();
        altered.input.as_mut().unwrap().text.push('!');
        assert_eq!(
            pending
                .verify(&hub, Some(&owner), &wrap(altered))
                .unwrap_err()
                .code,
            ErrorCode::ProtocolInvalidMessage
        );
        hub.github_drafts(&v1::ProjectGitHubDrafts {
            change: Some(v1::project_git_hub_drafts::Change::Dismiss(draft_id)),
            ..scope
        })
        .unwrap();
        assert_eq!(
            pending
                .verify(&hub, Some(&owner), &wrap(action))
                .unwrap_err()
                .code,
            ErrorCode::ProtocolInvalidMessage
        );
    }

    /// ADR-0146 (t-6185): the only difference from the saved draft a prepared comment may carry is the receipt marker of its own
    /// action id, and only from a machine whose link agreed on `github.action-receipts.v1`.
    #[tokio::test]
    async fn github_prepare_accepts_only_its_own_receipt_marker_from_a_machine_that_agreed() {
        use crate::router::ToNode;
        use crate::users::{Access, Role};
        use agora_protocol::github_action::receipt_suffix;
        for agreed in [true, false] {
            let hub = hub_with_test_github_binding();
            let mut capabilities = vec![agora_protocol::handshake::GITHUB_ACTION_PREPARE_V1.into()];
            if agreed {
                capabilities.push(agora_protocol::handshake::GITHUB_ACTION_RECEIPTS_V1.into());
            }
            let (_registration, mut routed) =
                hub.router().register_with_capabilities("n", capabilities);
            let owner = Access {
                role: Role::Owner,
                user: "owner".into(),
                projects: None,
                session: String::new(),
                session_key: None,
            };
            let scope = v1::ProjectGitHubDrafts {
                project_id: "github.com/owner/repo#root".into(),
                repository_id: 14,
                binding_node_id: "n".into(),
                change: Some(v1::project_git_hub_drafts::Change::Create(
                    v1::GitHubActionDraftInput {
                        kind: v1::GitHubItemKind::Issue.into(),
                        number: 1,
                        operation: v1::GitHubActionOperation::IssueComment.into(),
                        text: "Exact comment".into(),
                    },
                )),
            };
            let draft_id = hub.github_drafts(&scope).unwrap().drafts[0]
                .draft_id
                .clone();
            let prepare = v1::ProjectGitHubActionPrepare {
                project_id: scope.project_id.clone(),
                repository_id: 14,
                binding_node_id: "n".into(),
                draft_id: draft_id.clone(),
            };
            let envelope = v1::CommandRequest {
                command: Some(command_request::Command::ProjectGithubActionPrepare(
                    prepare.clone(),
                )),
                ..Default::default()
            };
            let pending = github_prepare::command(&hub, &owner, &envelope, &prepare, 0)
                .unwrap()
                .github_prepare
                .unwrap();
            let Some(ToNode::Command { request, .. }) = routed.recv().await else {
                panic!("expected a routed preparation")
            };
            let Some(command_request::Command::GithubActionPrepare(forwarded)) = request.command
            else {
                panic!("expected a machine-only command")
            };
            let marker = receipt_suffix(&[1; 16]);
            let mut action = v1::GitHubPreparedAction {
                project_id: forwarded.project_id,
                repository_id: 14,
                draft_id,
                node_id: "n".into(),
                input: forwarded.input,
                action_id: vec![1; 16],
                binding_revision: vec![2; 32],
                repository: "owner/repo".into(),
                app_id: 3,
                provider_revision: "OPEN@2026-12-01T00:00:00Z".into(),
                expires_at_ms: 4,
                receipt_suffix: marker.clone(),
                ..Default::default()
            };
            action.input.as_mut().unwrap().text.push_str(&marker);
            let wrap = |action| v1::CommandResponse {
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::GithubPreparedAction(action)),
                })),
                ..Default::default()
            };
            let verdict = |action| pending.verify(&hub, Some(&owner), &wrap(action));
            assert_eq!(verdict(action.clone()).is_ok(), agreed, "agreed: {agreed}");
            // Never: a marker of another id, a marker the text does not end with, or a marker kept in the text but not named.
            let other = receipt_suffix(&[9; 16]);
            let mut wrong = action.clone();
            wrong.receipt_suffix.clone_from(&other);
            wrong.input.as_mut().unwrap().text = format!("Exact comment{other}");
            assert!(verdict(wrong).is_err());
            let mut unended = action.clone();
            unended.input.as_mut().unwrap().text = "Exact comment".into();
            assert!(verdict(unended).is_err());
            let mut unnamed = action.clone();
            unnamed.receipt_suffix.clear();
            assert!(verdict(unnamed).is_err());
            // Without a marker, the saved draft unchanged, from either machine.
            let mut plain = action;
            plain.receipt_suffix.clear();
            plain.input.as_mut().unwrap().text = "Exact comment".into();
            assert!(verdict(plain).is_ok());
        }
    }

    #[tokio::test]
    async fn github_execute_is_owner_only_and_cannot_override_the_bound_machine() {
        use crate::router::ToNode;
        use crate::users::{Access, Role};
        let hub = hub_with_test_github_binding();
        let (_registration, mut routed) = hub.router().register_with_capabilities(
            "n",
            vec![agora_protocol::handshake::GITHUB_ACTIONS_V1.into()],
        );
        let mut request = v1::GitHubActionExecute {
            project_id: "github.com/owner/repo#root".into(),
            repository_id: 14,
            binding_node_id: "n".into(),
            decision: Some(v1::GitHubActionDecision {
                action_id: vec![1; 16],
                nonce: vec![2; 16],
                signature: vec![3; 64],
                ..Default::default()
            }),
        };
        let envelope = v1::CommandRequest::default();
        let owner = Access {
            user: "owner".into(),
            role: Role::Owner,
            projects: None,
            session: String::new(),
            session_key: None,
        };
        let scoped = Access {
            projects: Some(["n/github.com/owner/repo#root".into()].into()),
            ..owner.clone()
        };
        assert!(
            matches!(github_prepare::execute(&hub, &scoped, &envelope, &request, 0), Err(e) if e.code == ErrorCode::AuthForbidden)
        );
        request.binding_node_id = "other".into();
        assert!(github_prepare::execute(&hub, &owner, &envelope, &request, 0).is_err());
        assert!(routed.try_recv().is_err());
        request.binding_node_id = "n".into();
        let _pending = github_prepare::execute(&hub, &owner, &envelope, &request, 0).unwrap();
        let Some(ToNode::Command {
            request: forwarded, ..
        }) = routed.recv().await
        else {
            panic!("expected a routed decision")
        };
        let Some(command_request::Command::GithubActionExecute(forwarded)) = forwarded.command
        else {
            panic!("expected a GitHub decision")
        };
        assert!(forwarded.binding_node_id.is_empty());
        assert_eq!(forwarded.repository_id, 14);
        assert_eq!(forwarded.decision, request.decision);
    }

    /// ADR-0172 decision 1: a binding read through the machine's own `gh` login is said read-only, and no action is offered on it even
    /// where the machine offers actions (an App binding of another project there); drafts stay, since they live in the hub.
    #[tokio::test]
    async fn a_gh_binding_is_read_only_and_offers_no_action() {
        use crate::users::{Access, Role};
        let owner = Access {
            role: Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        };
        let request = v1::CommandRequest {
            command: Some(command_request::Command::ProjectGithubGet(
                v1::ProjectGitHubGet {
                    project_id: "github.com/owner/repo#root".into(),
                    refresh: false,
                },
            )),
            ..Default::default()
        };
        for read_only in [false, true] {
            let hub = hub_with_github_binding(read_only);
            let (_registration, _routed) = hub.router().register_with_capabilities(
                "n",
                vec![
                    agora_protocol::handshake::GITHUB_ACTION_PREPARE_V1.into(),
                    agora_protocol::handshake::GITHUB_ACTIONS_V1.into(),
                ],
            );
            let page = match settings::github_project_command(&hub, &owner, &request)
                .await
                .unwrap()
                .result
                .unwrap()
            {
                command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::ProjectGithub(page)),
                }) => page,
                other => panic!("{other:?}"),
            };
            assert_eq!(page.read_only, read_only);
            assert!(page.can_draft);
            assert_eq!(page.can_prepare_action, !read_only);
            assert_eq!(page.can_read_action_status, !read_only);
        }
    }

    #[tokio::test]
    async fn github_reads_use_the_binding_machine_grant_and_viewers_cannot_refresh() {
        use crate::users::{Access, Role};
        let hub = hub_with_test_github_binding();
        let read = |grant: &str, refresh: bool| {
            let who = Access {
                role: Role::Viewer,
                user: "viewer".into(),
                projects: Some([grant.into()].into()),
                session: String::new(),
                session_key: None,
            };
            let request = v1::CommandRequest {
                command: Some(command_request::Command::ProjectGithubGet(
                    v1::ProjectGitHubGet {
                        project_id: "github.com/owner/repo#root".into(),
                        refresh,
                    },
                )),
                ..Default::default()
            };
            let hub = &hub;
            async move {
                settings::github_project_command(hub, &who, &request)
                    .await
                    .unwrap()
                    .result
                    .unwrap()
            }
        };
        let allowed = read("n/github.com/Owner/Repo#root", false).await;
        assert!(
            matches!(allowed, command_response::Result::Ok(v1::CommandOk { result: Some(command_ok::Result::ProjectGithub(page)) })
            if page.summary.as_ref().is_some_and(|s| s.issues[0].title == "Private issue") && !page.can_refresh)
        );
        assert!(
            matches!(read("another/github.com/owner/repo#root", false).await, command_response::Result::Ok(v1::CommandOk { result: Some(command_ok::Result::ProjectGithub(page)) }) if page.summary.is_none())
        );
        assert!(
            matches!(read("n/github.com/owner/repo#root", true).await, command_response::Result::Err(e) if e.code == "auth.forbidden")
        );
    }

    #[tokio::test]
    async fn github_drafts_are_private_idempotent_and_bound_to_the_tracked_repository() {
        use crate::users::{Access, Role};
        use v1::project_git_hub_drafts::Change;
        let hub = hub_with_test_github_binding();
        let owner = Access {
            role: Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        };
        let binding = v1::ProjectGitHubDrafts {
            project_id: "github.com/owner/repo#root".into(),
            repository_id: 14,
            binding_node_id: "n".into(),
            change: None,
        };
        let input = v1::GitHubActionDraftInput {
            kind: v1::GitHubItemKind::Issue.into(),
            operation: v1::GitHubActionOperation::IssueComment.into(),
            number: 1,
            text: "  Private draft @somebody\nsecond line  ".into(),
        };
        let call = |who: Access, request: v1::ProjectGitHubDrafts| {
            let hub = &hub;
            async move {
                settings::github_project_command(
                    hub,
                    &who,
                    &v1::CommandRequest {
                        command: Some(command_request::Command::ProjectGithubDrafts(request)),
                        ..Default::default()
                    },
                )
                .await
                .unwrap()
                .result
                .unwrap()
            }
        };
        let create = v1::ProjectGitHubDrafts {
            change: Some(Change::Create(input.clone())),
            ..binding.clone()
        };
        let result = call(owner.clone(), create.clone()).await;
        let command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::ProjectGithubDrafts(saved)),
        }) = result
        else {
            panic!("expected a draft queue")
        };
        assert_eq!(saved.drafts.len(), 1);
        assert_eq!(saved.drafts[0].input.as_ref(), Some(&input));
        assert_eq!(
            call(owner.clone(), create).await,
            call(owner.clone(), binding.clone()).await
        );
        let wrong_node = v1::ProjectGitHubDrafts {
            binding_node_id: "other".into(),
            ..binding.clone()
        };
        assert!(
            matches!(call(owner.clone(), wrong_node).await, command_response::Result::Err(e) if e.code == "protocol.invalid_message")
        );
        let wrong_operation = v1::ProjectGitHubDrafts {
            change: Some(Change::Create(v1::GitHubActionDraftInput {
                operation: v1::GitHubActionOperation::PullApprove.into(),
                ..input
            })),
            ..binding.clone()
        };
        assert!(
            matches!(call(owner.clone(), wrong_operation).await, command_response::Result::Err(e) if e.code == "protocol.invalid_message")
        );
        let scoped = Access {
            role: Role::Owner,
            projects: Some(["n/github.com/owner/repo#root".into()].into()),
            ..owner.clone()
        };
        assert!(
            matches!(call(scoped, binding.clone()).await, command_response::Result::Err(e) if e.code == "auth.forbidden")
        );
        let dismiss = v1::ProjectGitHubDrafts {
            change: Some(Change::Dismiss(saved.drafts[0].draft_id.clone())),
            ..binding.clone()
        };
        assert!(matches!(call(owner.clone(), dismiss).await,
            command_response::Result::Ok(v1::CommandOk { result: Some(command_ok::Result::ProjectGithubDrafts(queue)) }) if queue.drafts.is_empty()));
        let closed = v1::GitHubActionDraftInput {
            kind: v1::GitHubItemKind::Issue.into(),
            operation: v1::GitHubActionOperation::IssueReopen.into(),
            number: 42,
            text: String::new(),
        };
        let reopen = v1::ProjectGitHubDrafts {
            change: Some(Change::Create(closed.clone())),
            ..binding.clone()
        };
        assert!(matches!(call(owner.clone(), reopen).await,
            command_response::Result::Ok(v1::CommandOk { result: Some(command_ok::Result::ProjectGithubDrafts(queue)) })
            if queue.drafts[0].input.as_ref() == Some(&closed)));
        let close = v1::ProjectGitHubDrafts {
            change: Some(Change::Create(v1::GitHubActionDraftInput {
                operation: v1::GitHubActionOperation::IssueClose.into(),
                ..closed
            })),
            ..binding
        };
        assert!(
            matches!(call(owner, close).await, command_response::Result::Err(e) if e.code == "protocol.invalid_message")
        );
        assert!(hub.view().0.tasks.is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod preview_suggestion_tests {
    use super::*;

    fn suggested(node: &str, agent: &str) -> v1::Event {
        v1::Event {
            producer_id: node.into(),
            seq: 1,
            at_ms: 1,
            body: Some(v1::event::Body::PreviewSuggested(v1::PreviewSuggested {
                agent_id: agent.into(),
                port: 5173,
                note: String::new(),
            })),
        }
    }

    /// `user`, made a member of the hub if they are not one yet.
    fn person(hub: &Hub, user: &str) -> crate::hub::Starter {
        hub.starter(user).unwrap_or_else(|| {
            crate::users::Users::new(hub.store())
                .add(user, crate::users::Role::Member, 1)
                .unwrap();
            hub.starter(user).unwrap()
        })
    }

    fn starts(hub: &Hub, node: &str, agent: &str, user: &str) {
        hub.note_starter(node, agent, &person(hub, user));
    }

    /// ADR-0088 Amendment A point 7: a suggestion goes to the owner and to the person who started the agent from a window, no one else;
    /// one the node noticed itself (no agent) to the owner only.
    #[test]
    fn a_suggestion_reaches_the_owner_and_the_person_who_started_the_agent() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let e = suggested("n", "agent-7");
        assert!(commands::preview_visible(&hub, &e, true, "owner"));
        assert!(!commands::preview_visible(&hub, &e, false, "eda"));
        starts(&hub, "n", "agent-7", "eda");
        assert!(commands::preview_visible(&hub, &e, false, "eda"));
        assert!(!commands::preview_visible(&hub, &e, false, "ali"));
        // The same agent id on another machine is another agent.
        assert!(!commands::preview_visible(
            &hub,
            &suggested("m", "agent-7"),
            false,
            "eda"
        ));
        assert!(!commands::preview_visible(
            &hub,
            &suggested("n", ""),
            false,
            "eda"
        ));
        // A later start of the same id is its starter's.
        starts(&hub, "n", "agent-7", "ali");
        assert!(commands::preview_visible(&hub, &e, false, "ali"));
        assert!(!commands::preview_visible(&hub, &e, false, "eda"));
    }

    /// ADR-0088 Amendment B: the withdrawal of a suggestion goes exactly where the suggestion went.
    #[test]
    fn a_withdrawn_suggestion_goes_where_the_suggestion_went() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let gone = |node: &str, agent: &str| v1::Event {
            producer_id: node.into(),
            seq: 2,
            at_ms: 2,
            body: Some(v1::event::Body::PreviewSuggestionGone(
                v1::PreviewSuggestionGone {
                    agent_id: agent.into(),
                    port: 5173,
                },
            )),
        };
        let e = gone("n", "agent-7");
        assert!(commands::preview_visible(&hub, &e, true, "owner"));
        assert!(!commands::preview_visible(&hub, &e, false, "eda"));
        starts(&hub, "n", "agent-7", "eda");
        for (event, user, owner, want) in [
            (&e, "eda", false, true),
            (&e, "ali", false, false),
            (&gone("m", "agent-7"), "eda", false, false),
            (&gone("n", ""), "eda", false, false),
            (&gone("n", ""), "owner", true, true),
        ] {
            assert_eq!(
                commands::preview_visible(&hub, event, owner, user),
                want,
                "{event:?} for {user}"
            );
        }
    }

    /// A node can give a forgotten agent's id again: the starter goes with the agent, and all of a forgotten machine's with it.
    #[test]
    fn a_forgotten_agent_or_machine_forgets_its_starters() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        starts(&hub, "n", "agent-1", "eda");
        starts(&hub, "n", "agent-2", "eda");
        starts(&hub, "m", "agent-1", "ali");
        hub.forget_starters(|k| k == "n/agent-1");
        assert_eq!(hub.started_by("n", "agent-1"), None);
        assert_eq!(hub.started_by("n", "agent-2").as_deref(), Some("eda"));
        hub.forget_starters(|k| k.starts_with("n/"));
        assert_eq!(hub.started_by("n", "agent-2"), None);
        assert_eq!(hub.started_by("m", "agent-1").as_deref(), Some("ali"));
    }

    /// A restarted hub still tells the person who started an agent of its ports; a removed person's record goes with them, so a later
    /// person of the same name does not get them.
    #[test]
    fn a_restarted_hub_knows_who_started_an_agent_and_a_removed_person_is_forgotten() {
        let dir = std::env::temp_dir().join(format!("agora-starters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let open = || Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let hub = open();
        let eda = crate::users::Users::new(hub.store())
            .add("eda", crate::users::Role::Member, 1)
            .unwrap();
        assert_eq!(eda.id, "eda");
        starts(&hub, "n", "agent-1", "eda");
        starts(&hub, "n", "agent-2", "ali");
        drop(hub);
        let hub = open();
        assert_eq!(hub.started_by("n", "agent-1").as_deref(), Some("eda"));
        let e = suggested("n", "agent-1");
        assert!(commands::preview_visible(&hub, &e, false, "eda"));
        assert!(!commands::preview_visible(&hub, &e, false, "ali"));
        assert!(crate::users::Users::new(hub.store()).remove("eda").unwrap());
        assert_eq!(hub.started_by("n", "agent-1"), None);
        assert_eq!(hub.started_by("n", "agent-2").as_deref(), Some("ali"));
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The answer to a start can come after its person was removed: it writes nothing, so a later person of that name, added after the
    /// answer or before it, is not told of the agent's ports.
    #[test]
    fn a_late_answer_does_not_give_a_removed_persons_agent_to_the_next_of_that_name() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let users = crate::users::Users::new(hub.store());
        let add = |at| users.add("eda", crate::users::Role::Member, at).unwrap().id;
        assert_eq!(add(1), "eda");
        starts(&hub, "n", "agent-3", "ali");
        let first = hub.starter("eda").unwrap();
        assert!(users.remove("eda").unwrap());
        hub.note_starter("n", "agent-1", &first);
        hub.note_starter("n", "agent-3", &first);
        assert_eq!(add(2), "eda", "the name is given again");
        assert_eq!(hub.started_by("n", "agent-1"), None);
        assert_eq!(
            hub.started_by("n", "agent-3"),
            None,
            "nor the earlier one's"
        );
        hub.note_starter("n", "agent-2", &first);
        assert_eq!(hub.started_by("n", "agent-2"), None);
        starts(&hub, "n", "agent-2", "eda");
        assert_eq!(hub.started_by("n", "agent-2").as_deref(), Some("eda"));
    }

    #[test]
    fn the_hub_remembers_a_bounded_number_of_starters() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let prefix = crate::hub::STARTER_PREFIX;
        let (eda, ali) = (person(&hub, "eda"), person(&hub, "ali"));
        for i in 0..12 {
            hub.keep_starter(&format!("{prefix}n/agent-{i}"), &eda, 10)
                .unwrap();
        }
        assert_eq!(
            hub.started_by("n", "agent-1"),
            None,
            "the oldest are forgotten"
        );
        assert_eq!(hub.started_by("n", "agent-2").as_deref(), Some("eda"));
        assert_eq!(hub.started_by("n", "agent-11").as_deref(), Some("eda"));
        // One started again takes no second place.
        hub.keep_starter(&format!("{prefix}n/agent-2"), &ali, 10)
            .unwrap();
        assert_eq!(hub.started_by("n", "agent-2").as_deref(), Some("ali"));
        assert_eq!(hub.started_by("n", "agent-3").as_deref(), Some("eda"));
        starts(&hub, "n", "", "eda");
        assert_eq!(hub.starter(""), None);
        assert_eq!(hub.started_by("n", ""), None);
    }
}

/// ADR-0019 Amendment A (t-601): `ReleaseList` lists what `<hub>/releases` keeps, newest first: every channel for the owner's window,
/// none for a member or a viewer, and only the asked channel for a node (never every channel); a hub that keeps no releases says so.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod release_list_tests {
    use super::*;
    use crate::users::{Access, Role};

    fn keep(dir: &std::path::Path, version: &str) {
        let at = dir.join(version);
        std::fs::create_dir_all(&at).unwrap();
        let channel = agora_protocol::release::channel_of(version);
        std::fs::write(
            at.join("agora-manifest.json"),
            format!(
                "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{channel}\",\"published_ms\":1,\"targets\":[{{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":3,\"sha256\":\"{}\"}}]}}\n",
                "b".repeat(64)
            ),
        )
        .unwrap();
        std::fs::write(at.join("agora-manifest.json.sig"), "sig").unwrap();
    }

    fn ask(channel: &str) -> v1::CommandRequest {
        v1::CommandRequest {
            request_id: "r".into(),
            command: Some(command_request::Command::ReleaseList(v1::ReleaseList {
                channel: channel.into(),
            })),
            ..Default::default()
        }
    }

    fn versions(resp: v1::CommandResponse) -> Result<Vec<String>, String> {
        match resp.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::ReleaseList(l)),
            })) => {
                assert_eq!(l.hub_version, env!("CARGO_PKG_VERSION"));
                Ok(l.releases.into_iter().map(|r| r.version).collect())
            }
            Some(command_response::Result::Err(e)) => Err(e.code),
            other => panic!("{other:?}"),
        }
    }

    /// ADR-0019 Amendment C (t-5509 schema step): `ReleaseKeep` and `HubRestart` are the unscoped owner's; the hub names the
    /// capability it does not offer for `HubRestart` on a hub without the restarter (`hub_restart` takes it when there is one, C3), and
    /// for `ReleaseKeep` on a hub without the keeper (`release_keep` takes it when there is one, slice 2b), and refuses anyone else (a member, a viewer, an owner limited to projects).
    #[tokio::test]
    async fn keeping_a_release_and_the_hub_restart_are_the_unscoped_owners_and_not_offered_yet() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let who = |role, projects: Option<std::collections::BTreeSet<String>>| Access {
            role,
            user: "u".into(),
            projects,
            session: String::new(),
            session_key: None,
        };
        let err = |who: &Access, command: command_request::Command, node: &str| {
            let req = v1::CommandRequest {
                request_id: "r".into(),
                target_node: node.into(),
                command: Some(command),
                ..Default::default()
            };
            match release_command(&hub, who, &req).unwrap().result {
                Some(command_response::Result::Err(e)) => (e.code.clone(), format!("{e:?}")),
                other => panic!("{other:?}"),
            }
        };
        let keep = || {
            command_request::Command::ReleaseKeep(v1::ReleaseKeep {
                version: "0.3.70".into(),
            })
        };
        let restart = || command_request::Command::HubRestart(v1::HubRestart {});
        let owner = who(Role::Owner, None);
        let (code, seen) = err(&owner, keep(), "");
        assert_eq!(code, "protocol.capability_missing");
        assert!(
            seen.contains(agora_protocol::handshake::HUB_RELEASES_CHECK_V1),
            "{seen}"
        );
        let (code, seen) = err(&owner, restart(), "");
        assert_eq!(code, "protocol.capability_missing");
        assert!(
            seen.contains(agora_protocol::handshake::HUB_RESTART_V1),
            "{seen}"
        );
        let scoped = who(Role::Owner, Some(["n/p".to_string()].into()));
        for w in [&scoped, &who(Role::Member, None), &who(Role::Viewer, None)] {
            assert_eq!(err(w, keep(), "").0, "auth.forbidden");
            assert_eq!(err(w, restart(), "").0, "auth.forbidden");
        }
        assert_eq!(err(&owner, keep(), "n").0, "protocol.invalid_message");
        assert_eq!(err(&owner, restart(), "n").0, "protocol.invalid_message");
    }

    /// ADR-0125 Amendment C (t-6479): only the unscoped owner's window is offered `task.review.set.v1`.
    #[test]
    fn only_the_unscoped_owner_is_offered_the_review_switch() {
        let who = |role, projects: Option<std::collections::BTreeSet<String>>| Access {
            role,
            user: "u".into(),
            projects,
            session: String::new(),
            session_key: None,
        };
        let offered = |access: &Access| {
            super::client::client_welcome(access, 0)
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::TASK_REVIEW_SET_V1)
        };
        assert!(offered(&who(Role::Owner, None)));
        for w in [
            who(Role::Owner, Some(["n/p".to_string()].into())),
            who(Role::Member, None),
            who(Role::Viewer, None),
        ] {
            assert!(!offered(&w), "{:?}", w.role);
        }
    }

    /// ADR-0169 Amendment A (t-6269 S3d-5): only the unscoped owner's window is offered `flow.v1` by the hub (the shared board's Flow
    /// page): `Route::SharedFlow` takes no other window's flow command.
    #[test]
    fn only_the_unscoped_owner_is_offered_the_shared_flow() {
        let who = |role, projects: Option<std::collections::BTreeSet<String>>| Access {
            role,
            user: "u".into(),
            projects,
            session: String::new(),
            session_key: None,
        };
        let offered = |access: &Access| {
            super::client::client_welcome(access, 0)
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::FLOW_V1)
        };
        assert!(offered(&who(Role::Owner, None)));
        // ADR-0185 step 14 (t-9230): the unscoped owner is offered pinned specialist flows too; nobody else is.
        let specialists = |access: &Access| {
            super::client::client_welcome(access, 0)
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::FLOW_SPECIALISTS_V1)
        };
        assert!(specialists(&who(Role::Owner, None)));
        for w in [
            who(Role::Owner, Some(["n/p".to_string()].into())),
            who(Role::Member, None),
            who(Role::Viewer, None),
        ] {
            assert!(!specialists(&w), "{:?}", w.role);
        }
        // ADR-0169 Amendment D (t-11088 c3): and several flows on the shared board; nobody else is.
        let many = |access: &Access| {
            super::client::client_welcome(access, 0)
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::FLOW_MANY_V1)
        };
        assert!(many(&who(Role::Owner, None)));
        for w in [
            who(Role::Owner, Some(["n/p".to_string()].into())),
            who(Role::Member, None),
            who(Role::Viewer, None),
        ] {
            assert!(!many(&w), "{:?}", w.role);
        }
        for w in [
            who(Role::Owner, Some(["n/p".to_string()].into())),
            who(Role::Member, None),
            who(Role::Viewer, None),
        ] {
            assert!(!offered(&w), "{:?}", w.role);
        }
    }

    /// ADR-0019 Amendment C, C3 step 3 (t-5509): a hub told how to restart (under `agora supervise hub`) takes its unscoped owner's
    /// `HubRestart`: the check's answer (the version, or its refusal), one at a time (`update.busy` while one is ready), a refusal
    /// letting the next one try; anyone else, and a request naming a node, is left to `release_command`'s refusals. Only that owner's
    /// window is offered `hub.restart.v1`, and only by such a hub.
    #[tokio::test]
    async fn the_unscoped_owner_restarts_a_hub_told_how_one_at_a_time() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let who = |role, projects: Option<std::collections::BTreeSet<String>>| Access {
            role,
            user: "u".into(),
            projects,
            session: String::new(),
            session_key: None,
        };
        let req = |node: &str| v1::CommandRequest {
            request_id: "r".into(),
            target_node: node.into(),
            command: Some(command_request::Command::HubRestart(v1::HubRestart {})),
            ..Default::default()
        };
        let owner = who(Role::Owner, None);
        // Not told how: left to `release_command` (`protocol.capability_missing`), and not offered.
        assert!(hub_restart(&hub, &owner, &req("")).await.is_none());
        let offered = |access: &Access, restarts: bool| {
            let mut w = super::client::client_welcome(access, 0);
            super::client::offer_hub_restart(&mut w, access, restarts, false);
            w.capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::HUB_RESTART_V1)
        };
        assert!(!offered(&owner, false));
        assert!(offered(&owner, true));
        let scoped = who(Role::Owner, Some(["n/p".to_string()].into()));
        for w in [&scoped, &who(Role::Member, None), &who(Role::Viewer, None)] {
            assert!(!offered(w, true));
        }
        let ready = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(AtomicUsize::new(0));
        let (r, a) = (Arc::clone(&ready), Arc::clone(&asked));
        hub.restart_with(Arc::new(move || {
            a.fetch_add(1, Ordering::SeqCst);
            if r.load(Ordering::SeqCst) {
                Ok("0.3.99".to_string())
            } else {
                Err(Error::new(ErrorCode::UpdateHubNotNewer).with("version", "0.3.66"))
            }
        }));
        // Anyone else, or a request naming a node: not taken here, the check never runs.
        for w in [&scoped, &who(Role::Member, None), &who(Role::Viewer, None)] {
            assert!(hub_restart(&hub, w, &req("")).await.is_none());
        }
        assert!(hub_restart(&hub, &owner, &req("n")).await.is_none());
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        let answer = |resp: v1::CommandResponse| match resp.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::HubRestart(r)),
            })) => Ok(r.version),
            Some(command_response::Result::Err(e)) => Err(e.code),
            other => panic!("{other:?}"),
        };
        // Refused: answered with the check's code, and the next ask runs the check again.
        assert_eq!(
            answer(hub_restart(&hub, &owner, &req("")).await.unwrap().resp),
            Err("update.hub_not_newer".to_string())
        );
        ready.store(true, Ordering::SeqCst);
        assert_eq!(
            answer(hub_restart(&hub, &owner, &req("")).await.unwrap().resp),
            Ok("0.3.99".to_string())
        );
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // Ready to restart: another ask is busy, and its check does not run.
        assert_eq!(
            answer(hub_restart(&hub, &owner, &req("")).await.unwrap().resp),
            Err("update.busy".to_string())
        );
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    /// ADR-0019 Amendment D, D2 (t-6297): `HubRestartPlain` is taken from the unscoped owner of a hub told how, with its own restarter
    /// (never `HubRestart`'s), one at a time with `HubRestart` (a ready one of either makes the other busy); its refusal (too soon) lets
    /// the next try. Only that owner's window is offered `hub.restart.plain.v1`, and only by such a hub; a hub not told answers it in
    /// `release_command` as a missing capability.
    #[tokio::test]
    async fn the_unscoped_owner_restarts_a_hub_into_its_own_program_one_at_a_time() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let who = |role, projects: Option<std::collections::BTreeSet<String>>| Access {
            role,
            user: "u".into(),
            projects,
            session: String::new(),
            session_key: None,
        };
        let req = |node: &str, plain: bool| v1::CommandRequest {
            request_id: "r".into(),
            target_node: node.into(),
            command: Some(if plain {
                command_request::Command::HubRestartPlain(v1::HubRestartPlain {})
            } else {
                command_request::Command::HubRestart(v1::HubRestart {})
            }),
            ..Default::default()
        };
        let owner = who(Role::Owner, None);
        assert!(hub_restart(&hub, &owner, &req("", true)).await.is_none());
        match release_command(&hub, &owner, &req("", true))
            .unwrap()
            .result
        {
            Some(command_response::Result::Err(e)) => {
                assert_eq!(e.code, "protocol.capability_missing");
                assert!(
                    format!("{e:?}").contains(agora_protocol::handshake::HUB_RESTART_PLAIN_V1),
                    "{e:?}"
                );
            }
            other => panic!("{other:?}"),
        }
        let offered = |access: &Access, restarts: bool, plain: bool| {
            let mut w = super::client::client_welcome(access, 0);
            super::client::offer_hub_restart(&mut w, access, restarts, plain);
            let has = |word: &str| w.capabilities.iter().any(|c| c == word);
            (
                has(agora_protocol::handshake::HUB_RESTART_V1),
                has(agora_protocol::handshake::HUB_RESTART_PLAIN_V1),
            )
        };
        assert_eq!(offered(&owner, false, true), (false, true));
        assert_eq!(offered(&owner, true, false), (true, false));
        assert_eq!(offered(&owner, true, true), (true, true));
        let scoped = who(Role::Owner, Some(["n/p".to_string()].into()));
        for w in [&scoped, &who(Role::Member, None), &who(Role::Viewer, None)] {
            assert_eq!(offered(w, true, true), (false, false));
        }
        let soon = Arc::new(AtomicBool::new(true));
        let asked = Arc::new(AtomicUsize::new(0));
        let (s, a) = (Arc::clone(&soon), Arc::clone(&asked));
        hub.restart_plain_with(Arc::new(move || {
            a.fetch_add(1, Ordering::SeqCst);
            if s.load(Ordering::SeqCst) {
                Err(Error::new(ErrorCode::NodeRestartTooSoon).with("retry_after_s", 90_i64))
            } else {
                Ok("0.3.69".to_string())
            }
        }));
        let updates = Arc::new(AtomicUsize::new(0));
        let u = Arc::clone(&updates);
        hub.restart_with(Arc::new(move || {
            u.fetch_add(1, Ordering::SeqCst);
            Ok("0.3.99".to_string())
        }));
        for w in [&scoped, &who(Role::Member, None), &who(Role::Viewer, None)] {
            assert!(hub_restart(&hub, w, &req("", true)).await.is_none());
        }
        assert!(hub_restart(&hub, &owner, &req("n", true)).await.is_none());
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        let answer = |resp: v1::CommandResponse| match resp.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::HubRestart(r)),
            })) => Ok(r.version),
            Some(command_response::Result::Err(e)) => Err(e.code),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            answer(
                hub_restart(&hub, &owner, &req("", true))
                    .await
                    .unwrap()
                    .resp
            ),
            Err("node.restart_too_soon".to_string())
        );
        soon.store(false, Ordering::SeqCst);
        assert_eq!(
            answer(
                hub_restart(&hub, &owner, &req("", true))
                    .await
                    .unwrap()
                    .resp
            ),
            Ok("0.3.69".to_string())
        );
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(
            updates.load(Ordering::SeqCst),
            0,
            "never the update's restarter"
        );
        // Ready: neither restart runs its check again.
        for plain in [true, false] {
            assert_eq!(
                answer(
                    hub_restart(&hub, &owner, &req("", plain))
                        .await
                        .unwrap()
                        .resp
                ),
                Err("update.busy".to_string())
            );
        }
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(updates.load(Ordering::SeqCst), 0);
    }

    /// t-6439 F2660 (ADR-0019 Amendment D, D2; Amendment C, C3): a ready `HubRestartPlain` or `HubRestart` restarts the hub however the
    /// window that asked ended: its answer could not be sent, or its connection's task ended while the check ran (a session signed out, a
    /// hub that stepped down). A refused one gives the busy flag back in that case too, so the next is not answered `update.busy`.
    #[tokio::test]
    async fn an_accepted_hub_restart_goes_ahead_though_its_window_is_gone() {
        use crate::server::commands::{forward_command, Caller};
        use std::sync::atomic::Ordering;
        use std::sync::mpsc;
        use std::time::Duration;
        let owner = Access {
            role: Role::Owner,
            user: "u".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        };
        let req = |plain: bool| v1::CommandRequest {
            request_id: "r".into(),
            command: Some(if plain {
                command_request::Command::HubRestartPlain(v1::HubRestartPlain {})
            } else {
                command_request::Command::HubRestart(v1::HubRestart {})
            }),
            ..Default::default()
        };
        let hub_with = |plain: bool, restarter: crate::releases::Restarter| {
            let hub =
                Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
            if plain {
                hub.restart_plain_with(restarter);
            } else {
                hub.restart_with(restarter);
            }
            hub
        };
        let restarts = |hub: Arc<Hub>| async move {
            tokio::time::timeout(Duration::from_secs(5), hub.restart_requested())
                .await
                .is_ok()
        };
        // A restarter that says when it runs and answers `answer` once let go.
        let gated = |answer: Result<String, Error>| {
            let (ran, running) = mpsc::channel::<()>();
            let (let_go, wait) = mpsc::channel::<()>();
            let wait = std::sync::Mutex::new(wait);
            let restarter: crate::releases::Restarter = Arc::new(move || {
                let _ = ran.send(());
                let _ = wait.lock().unwrap().recv();
                answer.clone()
            });
            (restarter, running, let_go)
        };
        for plain in [true, false] {
            // The answer cannot be sent: the window's end is gone before the hub answers.
            let hub = hub_with(plain, Arc::new(|| Ok("0.3.69".to_string())));
            let (client, server) = tokio::io::duplex(64 * 1024);
            let (accepted, connected) = tokio::join!(
                agora_protocol::ws::accept_with_token(server),
                agora_protocol::ws::connect(client, "ws://localhost/")
            );
            let (mut conn, _) = accepted.unwrap();
            drop(connected.unwrap());
            let (relays, _queue) = hub.router().client();
            let sent = forward_command(
                &mut conn,
                &hub,
                &relays,
                &mut Vec::new(),
                3,
                &req(plain).encode_to_vec(),
                Caller {
                    who: &owner,
                    scope: None,
                    clone_session: 0,
                },
            )
            .await;
            assert!(sent.is_err(), "plain {plain}: the answer could not go");
            assert!(
                restarts(Arc::clone(&hub)).await,
                "plain {plain}: restarted all the same"
            );
            // The window's task ends while the check runs, which then finds the restart ready.
            let (restarter, running, let_go) = gated(Ok("0.3.69".to_string()));
            let hub = hub_with(plain, restarter);
            let (h, r) = (Arc::clone(&hub), req(plain));
            let asking = tokio::spawn(async move {
                let owner = Access {
                    role: Role::Owner,
                    user: "u".into(),
                    projects: None,
                    session: String::new(),
                    session_key: None,
                };
                hub_restart(&h, &owner, &r).await.map(|a| a.resp)
            });
            tokio::task::spawn_blocking(move || running.recv().unwrap())
                .await
                .unwrap();
            asking.abort();
            assert!(
                asking.await.is_err(),
                "plain {plain}: the window's task ended first"
            );
            let_go.send(()).unwrap();
            assert!(
                restarts(Arc::clone(&hub)).await,
                "plain {plain}: the ready restart went ahead"
            );
            // The same, and the check refuses: the flag is given back, so the next is answered on its own.
            let (restarter, running, let_go) = gated(Err(Error::new(
                ErrorCode::NodeRestartTooSoon,
            )
            .with("retry_after_s", 90_i64)));
            let hub = hub_with(plain, restarter);
            let (h, r) = (Arc::clone(&hub), req(plain));
            let asking = tokio::spawn(async move {
                let owner = Access {
                    role: Role::Owner,
                    user: "u".into(),
                    projects: None,
                    session: String::new(),
                    session_key: None,
                };
                hub_restart(&h, &owner, &r).await.map(|a| a.resp)
            });
            tokio::task::spawn_blocking(move || running.recv().unwrap())
                .await
                .unwrap();
            asking.abort();
            assert!(asking.await.is_err());
            let_go.send(()).unwrap();
            let freed = tokio::time::timeout(Duration::from_secs(5), async {
                while hub.hub_restarting().load(Ordering::SeqCst) {
                    tokio::task::yield_now().await;
                }
            })
            .await;
            assert!(
                freed.is_ok(),
                "plain {plain}: the refused restart gave the flag back"
            );
            assert!(
                tokio::time::timeout(Duration::from_millis(200), hub.restart_requested())
                    .await
                    .is_err(),
                "plain {plain}: a refused restart restarts nothing"
            );
        }
    }

    /// ADR-0019 Amendment C, C3 step 2 (t-5509): an update newer than the hub goes ahead of it only to the node of its own home (by its
    /// certificate), for a release it keeps, on a hub that restarts into it; decision 9's cap holds for everything else.
    #[test]
    fn only_the_home_node_runs_ahead_of_a_hub_that_restarts() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let ca = crate::ca::Ca::generate("hub ca").unwrap();
        let issue = |node: &str| {
            let mut e = crate::enroll::Enrollment::new(hub.store());
            let code = e.create_code(now_ms()).unwrap();
            let (_, csr) = crate::ca::new_device_request().unwrap();
            e.redeem(&ca, &code, node, &csr, now_ms()).unwrap().cert_pem
        };
        let home = issue("home");
        issue("desk");
        hub.set_local_node_source(Box::new(move || {
            Some((b"home".to_vec(), home.clone().into_bytes()))
        }));
        let dir = std::env::temp_dir().join(format!("agora-test-ahead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let kept = |version: &str| {
            let at = dir.join(version);
            std::fs::create_dir_all(&at).unwrap();
            let manifest = format!(
                "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"stable\",\"published_ms\":1,\"targets\":[{{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":3,\"sha256\":\"{}\"}}]}}\n",
                "a".repeat(64)
            );
            std::fs::write(at.join(agora_protocol::release::MANIFEST_FILE), manifest).unwrap();
            std::fs::write(
                at.join(format!("{}.sig", agora_protocol::release::MANIFEST_FILE)),
                "sig",
            )
            .unwrap();
        };
        kept("999.0.0");
        let update = |version: &str| v1::CommandRequest {
            command: Some(command_request::Command::NodeUpdate(v1::NodeUpdate {
                version: version.into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        // A hub that keeps no releases and does not restart: never.
        assert!(!hub.home_update_ahead("home", &update("999.0.0")));
        hub.keep_releases_in(
            dir.clone(),
            |base: &std::path::Path, rel: &std::path::Path| std::fs::File::open(base.join(rel)),
        );
        assert!(!hub.home_update_ahead("home", &update("999.0.0")));
        hub.restart_with(Arc::new(|| Ok("999.0.0".to_string())));
        assert!(hub.home_update_ahead("home", &update("999.0.0")));
        // Another machine, a release not kept, a version not newer than the hub, another command: the cap holds.
        assert!(!hub.home_update_ahead("desk", &update("999.0.0")));
        assert!(!hub.home_update_ahead("home", &update("998.0.0")));
        assert!(!hub.home_update_ahead("home", &update(env!("CARGO_PKG_VERSION"))));
        assert!(!hub.home_update_ahead(
            "home",
            &v1::CommandRequest {
                command: Some(command_request::Command::ReleaseList(
                    v1::ReleaseList::default()
                )),
                ..Default::default()
            }
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The hub's command waits on [`Hub::restart_requested`]: a request made before it waits is not lost.
    #[tokio::test]
    async fn a_restart_asked_before_the_wait_is_not_lost() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        hub.request_restart();
        assert!(
            tokio::time::timeout(Duration::from_secs(5), hub.restart_requested())
                .await
                .is_ok(),
            "the restart was asked for"
        );
    }

    #[tokio::test]
    async fn the_owner_lists_every_channel_a_node_only_the_one_it_asks_for() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let who = |role| Access {
            role,
            user: "u".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        };
        // No releases folder told: the hub keeps none.
        let r = release_command(&hub, &who(Role::Owner), &ask("")).unwrap();
        assert_eq!(versions(r), Err("protocol.capability_missing".into()));

        let dir =
            std::env::temp_dir().join(format!("agora-hub-release-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for v in ["0.3.50", "0.3.51", "0.3.52-preview.1"] {
            keep(&dir, v);
        }
        hub.keep_releases_in(dir.clone(), |d, r| std::fs::File::open(d.join(r)));
        let owner = |c: &str| versions(release_command(&hub, &who(Role::Owner), &ask(c)).unwrap());
        assert_eq!(
            owner(""),
            Ok(vec![
                "0.3.52-preview.1".into(),
                "0.3.51".into(),
                "0.3.50".into()
            ])
        );
        assert_eq!(owner("stable"), Ok(vec!["0.3.51".into(), "0.3.50".into()]));
        assert_eq!(owner("nightly"), Err("protocol.invalid_message".into()));
        for role in [Role::Member, Role::Viewer] {
            let r = release_command(&hub, &who(role), &ask("")).unwrap();
            assert_eq!(versions(r), Err("auth.forbidden".into()));
        }
        // A request that names a node is not the hub's to answer this way.
        let mut aimed = ask("");
        aimed.target_node = "n".into();
        assert_eq!(
            versions(release_command(&hub, &who(Role::Owner), &aimed).unwrap()),
            Err("protocol.invalid_message".into())
        );

        // A node: only the channel it asks for.
        let node = |c: &str| {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            node_calls::post_for_node(&hub, "n", ask(c), &open, tx, false);
            versions(rx.try_recv().unwrap())
        };
        assert_eq!(node("preview"), Ok(vec!["0.3.52-preview.1".into()]));
        assert_eq!(node("stable"), Ok(vec!["0.3.51".into(), "0.3.50".into()]));
        assert_eq!(node(""), Err("protocol.invalid_message".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn available(resp: v1::CommandResponse) -> Vec<String> {
        match resp.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::ReleaseList(l)),
            })) => l.available.into_iter().map(|r| r.version).collect(),
            other => panic!("{other:?}"),
        }
    }

    /// ADR-0019 Amendment C, C2 (t-5509 slice 2a): the owner's answer names the known releases newer than the hub and every kept one; a
    /// node's answer never does, and the owner's look wakes no check on a hub that runs none.
    #[tokio::test]
    async fn the_owner_sees_the_known_releases_a_node_never_does() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let owner = Access {
            role: Role::Owner,
            user: "u".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        };
        let dir = std::env::temp_dir().join(format!(
            "agora-hub-release-available-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        keep(&dir, "0.3.50");
        let known = crate::releases::known_dir(&dir);
        // Newer than anything this hub could be, and one older than it (a replay): only the first is offered.
        keep(&known, "999.0.0");
        keep(&known, "0.0.1-preview.1");
        hub.keep_releases_in(dir.clone(), |d, r| std::fs::File::open(d.join(r)));
        let r = release_command(&hub, &owner, &ask("")).unwrap();
        assert_eq!(available(r), vec!["999.0.0".to_string()]);
        // The kept list is unchanged: `known/` is not a kept release.
        let r = release_command(&hub, &owner, &ask("")).unwrap();
        assert_eq!(versions(r), Ok(vec!["0.3.50".into()]));
        assert!(!hub.release_check().ask(u64::MAX), "no check runs here");

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        node_calls::post_for_node(&hub, "n", ask("stable"), &open, tx, false);
        assert!(available(rx.try_recv().unwrap()).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn keep_req(version: &str) -> v1::CommandRequest {
        v1::CommandRequest {
            request_id: "k".into(),
            command: Some(command_request::Command::ReleaseKeep(v1::ReleaseKeep {
                version: version.into(),
            })),
            ..Default::default()
        }
    }

    /// The kept version, or the error code.
    fn kept(resp: v1::CommandResponse) -> Result<String, String> {
        match resp.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::ReleaseKeep(k)),
            })) => Ok(k.release.unwrap().version),
            Some(command_response::Result::Err(e)) => Err(e.code),
            other => panic!("{other:?}"),
        }
    }

    async fn answered(a: crate::server::replica::Answer) -> v1::CommandResponse {
        match a {
            crate::server::replica::Answer::Now(r) => *r,
            crate::server::replica::Answer::Later(rx) => rx.await.unwrap(),
        }
    }

    /// ADR-0019 Amendment C, C3 step 1 (t-5509 slice 2b): the unscoped owner keeps a known release through the hub's keeper and is
    /// answered when it is kept; asked again, it is answered as kept. Only a release in `available`, one keep at a time, and a refusal
    /// comes back as its code. Anyone else, a request naming a node or a hub without a keeper is `release_command`'s to refuse.
    #[tokio::test]
    async fn the_owner_keeps_a_known_release_once_and_one_at_a_time() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let owner = Access {
            role: Role::Owner,
            user: "u".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        };
        let dir =
            std::env::temp_dir().join(format!("agora-hub-release-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let known = crate::releases::known_dir(&dir);
        for v in ["999.0.0", "998.0.0-preview.1", "0.0.1"] {
            keep(&known, v);
        }
        hub.keep_releases_in(dir.clone(), |d, r| std::fs::File::open(d.join(r)));
        // No keeper told: not taken here (the capability is missing, `release_command` says so).
        assert!(release_keep(&hub, &owner, &keep_req("999.0.0"), true).is_none());

        // The keeper waits for the test's word, then keeps it as `releases add` would (here: the folder), or refuses.
        let (go, wait) = std::sync::mpsc::channel::<Result<(), Error>>();
        let wait = std::sync::Mutex::new(wait);
        let kept_dir = dir.clone();
        hub.keep_known_releases_with(Arc::new(move |v: &str| {
            wait.lock().unwrap().recv().unwrap()?;
            keep(&kept_dir, v);
            Ok(())
        }));
        for (w, name) in [
            (
                Access {
                    projects: Some(["n/p".to_string()].into()),
                    ..owner.clone()
                },
                "scoped",
            ),
            (
                Access {
                    role: Role::Member,
                    ..owner.clone()
                },
                "member",
            ),
        ] {
            assert!(
                release_keep(&hub, &w, &keep_req("999.0.0"), true).is_none(),
                "{name}"
            );
        }
        let mut aimed = keep_req("999.0.0");
        aimed.target_node = "n".into();
        assert!(release_keep(&hub, &owner, &aimed, true).is_none());

        let ask = |v: &str, room: bool| release_keep(&hub, &owner, &keep_req(v), room).unwrap();
        // Not newer than the hub, or not known at all: never kept by name.
        assert_eq!(
            kept(answered(ask("0.0.1", true)).await),
            Err("update.not_available".into())
        );
        assert_eq!(
            kept(answered(ask("1000.0.0", true)).await),
            Err("update.not_available".into())
        );
        assert_eq!(
            kept(answered(ask("999.0.0", false)).await),
            Err("node.resource_limit".into())
        );

        let first = ask("999.0.0", true);
        assert!(matches!(first, crate::server::replica::Answer::Later(_)));
        // One at a time.
        assert_eq!(
            kept(answered(ask("998.0.0-preview.1", true)).await),
            Err("update.busy".into())
        );
        go.send(Ok(())).unwrap();
        assert_eq!(kept(answered(first).await), Ok("999.0.0".into()));
        // Asked again after a lost answer: kept already, answered at once.
        let again = ask("999.0.0", true);
        assert!(matches!(again, crate::server::replica::Answer::Now(_)));
        assert_eq!(kept(answered(again).await), Ok("999.0.0".into()));

        // A refused release comes back as its code, and the next keep may start.
        let preview = ask("998.0.0-preview.1", true);
        go.send(Err(
            Error::new(ErrorCode::UpdateSignature).with("what", "manifest")
        ))
        .unwrap();
        assert_eq!(
            kept(answered(preview).await),
            Err("update.signature".into())
        );
        for _ in 0..100 {
            if !hub
                .release_keeping()
                .load(std::sync::atomic::Ordering::Acquire)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let retry = ask("998.0.0-preview.1", true);
        go.send(Ok(())).unwrap();
        assert_eq!(kept(answered(retry).await), Ok("998.0.0-preview.1".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod takeover_tests {
    use super::*;
    use crate::devices::tests::Key;
    use tokio::io::DuplexStream;

    fn signed(key: &Key, device: &str, mut r: v1::HubRecord) -> v1::HubRecord {
        r.signer_device_id = device.into();
        r.signature = key.sign(&agora_protocol::hub_record::signed_message(&r));
        r
    }

    /// A hub at epoch 1 whose owner has `browser-1`, another person `browser-9`; and the owner's takeover record of epoch 2.
    fn setup() -> (Arc<Hub>, Key, Key, v1::HubRecord) {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let devices = crate::devices::Devices::new(hub.store());
        let mine = Key::new();
        devices
            .register("owner", &mine.register("browser-1", "Laptop", 1), 1)
            .unwrap();
        let theirs = Key::new();
        devices
            .register("eda", &theirs.register("browser-9", "Eda", 1), 1)
            .unwrap();
        let group = hub.group_id().unwrap();
        let record = |name: &str, epoch: u64| {
            let pem = crate::ca::Ca::generate(name)
                .unwrap()
                .cert_pem()
                .to_string();
            v1::HubRecord {
                group_id: group.clone(),
                epoch,
                serial: 1,
                hub_name: name.into(),
                addresses: vec![format!("{name}.local:7443")],
                ca_fingerprint: crate::hub_record::ca_fingerprint(&pem).unwrap(),
                ca_cert_pem: pem,
                issued_at_ms: 1,
                ..Default::default()
            }
        };
        let first = signed(&mine, "browser-1", record("blackview", 1));
        hub.publish_hub_record(first.clone(), 1).unwrap();
        let mut takeover = record("mac", 2);
        takeover.previous_record_hash = crate::hub_record::record_hash(&first);
        let takeover = signed(&mine, "browser-1", takeover);
        (Arc::new(hub), mine, theirs, takeover)
    }

    /// ADR-0086 step 3: the hub steps down only for the owner's record of a higher epoch of its own group; an epoch alone, another
    /// person's device, an older epoch or another group change nothing. Once down it stays down (a restart reads it back).
    #[test]
    fn a_hub_steps_down_only_on_the_owners_record_of_a_higher_epoch() {
        let (hub, mine, theirs, takeover) = setup();
        let code = |r: Result<bool, Error>| r.unwrap_err().code;
        let mut forged = takeover.clone();
        forged = signed(&theirs, "browser-9", forged);
        assert_eq!(
            code(hub.step_down(&forged, "n1", 5)),
            ErrorCode::HubRecordUntrusted
        );
        let mut same = takeover.clone();
        same.epoch = 1;
        let same = signed(&mine, "browser-1", same);
        assert_eq!(
            code(hub.step_down(&same, "n1", 5)),
            ErrorCode::HubRecordStale
        );
        let mut other = takeover.clone();
        other.group_id = "fedcba9876543210fedcba9876543210".into();
        let other = signed(&mine, "browser-1", other);
        assert_eq!(
            code(hub.step_down(&other, "n1", 5)),
            ErrorCode::HubRecordOtherGroup
        );
        assert!(hub.superseded().is_none());
        assert_eq!(hub.step_down(&takeover, "n1", 5), Ok(true));
        assert_eq!(hub.superseded(), Some(takeover.clone()));
        assert_eq!(hub.step_down(&takeover, "n1", 6), Ok(false));
        let rows = crate::audit::Audit::new(hub.store())
            .list(0, None, 100)
            .unwrap();
        assert!(rows
            .iter()
            .any(|r| r.action == "hub.superseded[epoch=2]" && r.node == "n1"));
    }

    /// Two machines show the records of two takeovers at once: whichever comes to its write first, the hub ends stepped down for the
    /// higher epoch, in its settings (what a restart reads) and in memory. The second one runs from between the first one's check and
    /// its write, where it gets a moment to finish; held out until the first is written, it ends after it.
    #[test]
    fn two_step_downs_at_once_leave_the_higher_epoch() {
        use crate::store::EventStore as _;
        let (hub, mine, _, second) = setup();
        let mut third = second.clone();
        third.epoch = 3;
        let third = signed(&mine, "browser-1", third);
        let (done, finished) = std::sync::mpsc::channel();
        let (other, theirs) = (Arc::clone(&hub), third.clone());
        hub.set_between(Box::new(move || {
            std::thread::spawn(move || {
                let _ = done.send(other.step_down(&theirs, "n3", 5));
            });
            std::thread::sleep(Duration::from_millis(500));
        }));
        assert_eq!(hub.step_down(&second, "n2", 5), Ok(true));
        assert_eq!(
            finished.recv_timeout(Duration::from_secs(10)).unwrap(),
            Ok(true)
        );
        assert_eq!(hub.superseded().map(|r| r.epoch), Some(3), "in memory");
        let stored = hub
            .store()
            .setting(crate::hub_record::SUPERSEDED_KEY)
            .unwrap()
            .unwrap();
        assert_eq!(
            crate::hub_record::decode(&stored).map(|r| r.epoch),
            Some(3),
            "in the settings"
        );
        // The lower epoch, shown again: nothing changes.
        assert_eq!(hub.step_down(&second, "n2", 6), Ok(false));
        assert_eq!(hub.superseded().map(|r| r.epoch), Some(3));
    }

    /// One set signs a hub record, for a publish and for a step down: the hub owner's own devices (the person `owner`), the set the
    /// machines mark as the owner's. A co-owner's, a member's and a viewer's device sign nothing: the hub keeps serving, and a publish is
    /// refused too, as no machine would follow such a record.
    #[test]
    fn only_the_owners_device_steps_a_hub_down_or_publishes() {
        let (hub, mine, _, takeover) = setup();
        let users = crate::users::Users::new(hub.store());
        let devices = crate::devices::Devices::new(hub.store());
        let mut others = Vec::new();
        for (name, role) in [
            ("Co", crate::users::Role::Owner),
            ("Mem", crate::users::Role::Member),
            ("View", crate::users::Role::Viewer),
        ] {
            let user = users.add(name, role, 1).unwrap();
            let key = Key::new();
            let id = format!("browser-{name}");
            devices
                .register(&user.id, &key.register(&id, name, 1), 1)
                .unwrap();
            others.push((key, id));
        }
        assert!(hub.owner_device_key("browser-1").is_some());
        for (key, id) in &others {
            assert_eq!(hub.owner_device_key(id), None);
            let r = signed(key, id, takeover.clone());
            assert_eq!(
                hub.step_down(&r, "n1", 5).unwrap_err().code,
                ErrorCode::HubRecordUntrusted
            );
            // A step-2 publish by that device: refused the same way.
            let mut next = hub.hub_record().unwrap();
            next.serial = 2;
            next.previous_record_hash = crate::hub_record::record_hash(&hub.hub_record().unwrap());
            let next = signed(key, id, next);
            let facts = crate::hub_record::Facts {
                name: next.hub_name.clone(),
                addresses: next.addresses.clone(),
                ca_pem: hub.hub_record().unwrap().ca_cert_pem,
            };
            assert_eq!(
                crate::hub_record::check_publish(
                    &next,
                    &hub.group_id().unwrap(),
                    &facts,
                    hub.hub_record().as_ref(),
                    hub.owner_device_key(id).as_deref(),
                )
                .unwrap_err()
                .code,
                ErrorCode::HubRecordUntrusted
            );
        }
        assert!(hub.superseded().is_none());
        let r = signed(&mine, "browser-1", takeover);
        assert_eq!(hub.step_down(&r, "n1", 5), Ok(true));
    }

    /// ADR-0086 step 3: the machine taking over publishes the next epoch's record: serial 1, chained to the record before, its own new
    /// CA and addresses, signed by the owner's own device. It keeps the CA before (with the time) for 90 days of (serial, key) pairs.
    /// The same CA, a skipped epoch, a broken chain, an address it does not serve, another person's device, or no record before: refused.
    #[test]
    fn a_takeover_publishes_the_next_epoch_with_a_new_ca_and_keeps_the_ca_before() {
        let (hub, mine, theirs, _) = setup();
        let before = hub.hub_record().unwrap();
        let ca = crate::ca::Ca::generate("mac").unwrap();
        let pem = ca.cert_pem().to_string();
        let facts_pem = pem.clone();
        hub.set_record_facts(Box::new(move || {
            Some(crate::hub_record::Facts {
                name: "mac".into(),
                addresses: vec!["mac.local:7443".into()],
                ca_pem: facts_pem.clone(),
            })
        }));
        let record = |epoch: u64, pem: &str, prev: String, address: &str| v1::HubRecord {
            group_id: before.group_id.clone(),
            epoch,
            serial: 1,
            hub_name: "mac".into(),
            addresses: vec![address.into()],
            ca_fingerprint: crate::hub_record::ca_fingerprint(pem).unwrap(),
            ca_cert_pem: pem.into(),
            previous_record_hash: prev,
            issued_at_ms: 1,
            ..Default::default()
        };
        let chained = crate::hub_record::record_hash(&before);
        let code = |r: v1::HubRecord| hub.take_over(&r, 10).unwrap_err().code;
        let invalid = ErrorCode::HubRecordInvalid;
        assert_eq!(
            code(signed(
                &mine,
                "browser-1",
                record(2, &before.ca_cert_pem, chained.clone(), "mac.local:7443")
            )),
            invalid
        );
        assert_eq!(
            code(signed(
                &mine,
                "browser-1",
                record(3, &pem, chained.clone(), "mac.local:7443")
            )),
            invalid
        );
        assert_eq!(
            code(signed(
                &mine,
                "browser-1",
                record(2, &pem, "0".repeat(64), "mac.local:7443")
            )),
            invalid
        );
        assert_eq!(
            code(signed(
                &mine,
                "browser-1",
                record(2, &pem, chained.clone(), "evil:1")
            )),
            invalid
        );
        assert_eq!(
            code(signed(
                &theirs,
                "browser-9",
                record(2, &pem, chained.clone(), "mac.local:7443")
            )),
            ErrorCode::HubRecordUntrusted
        );
        assert_eq!(hub.hub_record(), Some(before.clone()));
        assert_eq!(hub.previous_ca(10), None);
        let r = signed(
            &mine,
            "browser-1",
            record(2, &pem, chained, "mac.local:7443"),
        );
        // ADR-0203: a copy cut between two tables, with a removed phone's sign-in still in it.
        hub.store()
            .lock()
            .unwrap()
            .execute_batch(
                "INSERT INTO user_devices (device_id, user_id, name, public_key, created_ms, last_used_ms, revoked_ms)
                     VALUES ('phone', 'owner', 'Phone', x'01', 1, 1, 5), ('desk', 'owner', 'Desk', x'02', 1, 1, 0);
                 INSERT INTO sessions (token_hash, created_ms, expires_ms)
                     VALUES (x'aa', 1, 9999999999999), (x'bb', 1, 9999999999999), (x'cc', 1, 9999999999999);
                 INSERT INTO session_devices (token_hash, device_id) VALUES (x'aa', 'phone'), (x'aa', 'desk'), (x'bb', 'desk');",
            )
            .unwrap();
        hub.take_over(&r, 10).unwrap();
        let left: (String, String) = hub
            .store()
            .lock()
            .unwrap()
            .query_row(
                "SELECT (SELECT group_concat(hex(token_hash)) FROM (SELECT token_hash FROM sessions ORDER BY token_hash)),
                        (SELECT group_concat(hex(token_hash)) FROM session_devices)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(left, ("BB,CC".to_string(), "BB".to_string()));
        assert_eq!(hub.hub_record(), Some(r));
        assert_eq!(hub.hub_epoch(), 2);
        assert_eq!(hub.previous_ca(10 + 1000), Some(before.ca_cert_pem.clone()));
        assert_eq!(
            hub.previous_ca(10 + crate::hub_record::OLD_CA_TRUST_MS),
            None
        );
        let rows = crate::audit::Audit::new(hub.store())
            .list(0, None, 100)
            .unwrap();
        assert!(rows.iter().any(|r| r.action == "hub.takeover[epoch=2]"));
        // A hub with no record before has nothing to take over from.
        let fresh = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let any = signed(
            &mine,
            "browser-1",
            record(2, &pem, String::new(), "mac.local:7443"),
        );
        assert_eq!(
            fresh.take_over(&any, 10).unwrap_err().code,
            ErrorCode::HubTakeoverNoRecord
        );
    }

    /// A certificate of `ca` for `node` with the serial `serial_hex` and a key of its own: what the key of the CA before a takeover
    /// could mint for a machine enrolled under it.
    fn minted(ca: &crate::ca::Ca, node: &str, serial_hex: &str) -> String {
        use rcgen::{
            CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, Issuer, KeyPair,
            SerialNumber,
        };
        let ca_key = KeyPair::from_pem(&ca.key_pem()).unwrap();
        let issuer = Issuer::from_ca_cert_pem(ca.cert_pem(), &ca_key).unwrap();
        let mut p = CertificateParams::default();
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, node);
        p.distinguished_name = dn;
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        let serial: Vec<u8> = (0..serial_hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&serial_hex[i..i + 2], 16).unwrap())
            .collect();
        p.serial_number = Some(SerialNumber::from_slice(&serial));
        p.signed_by(&KeyPair::generate().unwrap(), &issuer)
            .unwrap()
            .pem()
    }

    fn peer_identity(
        cert_pem: &str,
        previous: Option<&crate::hub_record::PreviousCa>,
    ) -> crate::tls::NodeIdentity {
        use rustls::pki_types::pem::PemObject;
        let der: Vec<rustls::pki_types::CertificateDer<'static>> =
            rustls::pki_types::CertificateDer::pem_slice_iter(cert_pem.as_bytes())
                .collect::<Result<_, _>>()
                .unwrap();
        crate::tls::identity_with(Some(&der), previous.map(|p| p.pem.as_str())).unwrap()
    }

    /// White/agent-73's review of 6c7bdd0ab: the hub asked for the CA before a takeover only inside its window, so after 90 days a
    /// certificate minted with that CA's key, carrying an enrolled serial and any key, was taken as one of the hub's own CA and let in
    /// by its serial alone, while the TLS layer still trusted that root (it was loaded at start). Which CA signed it is now decided with
    /// the CA as kept, whatever the time: inside the window such a certificate counts only as its enrolled (serial, key) pair, after it
    /// (the clock moved on in a hub still running, or a hub started after it) not at all, with the right key or another; a takeover
    /// time that cannot be read takes none.
    #[test]
    fn a_certificate_of_the_ca_before_is_refused_after_its_window_with_any_key() {
        use crate::hub_record::{OLD_CA_TRUST_MS, PREVIOUS_CA_KEY, TAKEOVER_AT_KEY};
        use crate::store::EventStore;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let old = crate::ca::Ca::generate("old").unwrap();
        // The machine enrolled under the hub before (its row came over with the export).
        let (_, csr) = crate::ca::new_device_request().unwrap();
        let mut e = Enrollment::new(hub.store());
        let code = e.create_code(1000).unwrap();
        let issued = e.redeem(&old, &code, "laptop", &csr, 2000).unwrap();
        let at = 10_000;
        hub.store()
            .set_setting(PREVIOUS_CA_KEY, old.cert_pem().as_bytes())
            .unwrap();
        hub.store()
            .set_setting(TAKEOVER_AT_KEY, at.to_string().as_bytes())
            .unwrap();
        let previous = hub.previous_ca_kept().unwrap();
        let genuine = peer_identity(&issued.cert_pem, Some(&previous));
        let forged = peer_identity(&minted(&old, "laptop", &issued.serial_hex), Some(&previous));
        assert_eq!(forged.serial_hex, issued.serial_hex, "the enrolled serial");
        assert!(genuine.from_previous_ca && forged.from_previous_ca);
        // The hole: by its serial alone the forged certificate is an active device.
        assert!(e.is_active(&forged.serial_hex).unwrap());
        let inside = at + OLD_CA_TRUST_MS - 1;
        assert!(admits(&hub, &genuine, Some(&previous), inside));
        assert!(
            !admits(&hub, &forged, Some(&previous), inside),
            "another key"
        );
        let after = at + OLD_CA_TRUST_MS + 1;
        assert_eq!(hub.previous_ca(after), None, "the window ended");
        assert_eq!(
            hub.previous_ca_kept(),
            Some(previous.clone()),
            "the CA is kept"
        );
        let (genuine_after, forged_after) = (
            peer_identity(&issued.cert_pem, hub.previous_ca_kept().as_ref()),
            peer_identity(
                &minted(&old, "laptop", &issued.serial_hex),
                hub.previous_ca_kept().as_ref(),
            ),
        );
        assert!(
            !admits(&hub, &genuine_after, Some(&previous), after),
            "the right key, after"
        );
        assert!(
            !admits(&hub, &forged_after, Some(&previous), after),
            "another key, after"
        );
        // A takeover time that cannot be read takes none.
        hub.store().set_setting(TAKEOVER_AT_KEY, b"soon").unwrap();
        let unreadable = hub.previous_ca_kept().unwrap();
        assert_eq!(unreadable.takeover_at_ms, None);
        assert!(!admits(&hub, &genuine, Some(&unreadable), inside));
    }

    /// The gated record fetch: the tag of this hub's group over a fresh nonce gets the record (after a step down, the one it stepped
    /// down for); a wrong tag, a nonce answered before, another path, or a fourth try from one source within ten seconds gets nothing.
    #[test]
    fn the_record_is_fetched_only_with_the_groups_tag_and_once_per_nonce() {
        use prost::Message;
        let (hub, _, _, takeover) = setup();
        let group = hub.group_id().unwrap();
        let key = ring::hmac::Key::new(
            ring::hmac::HMAC_SHA256,
            &agora_protocol::hub_record::group_key(&group).unwrap(),
        );
        let path = |n: u8| {
            let nonce = [n; 16];
            let tag: [u8; 32] = ring::hmac::sign(
                &key,
                &agora_protocol::hub_record::record_tag_message(&nonce),
            )
            .as_ref()
            .try_into()
            .unwrap();
            agora_protocol::hub_record::record_path(&nonce, &tag)
        };
        let a: Option<std::net::IpAddr> = Some("192.168.1.5".parse().unwrap());
        let b: Option<std::net::IpAddr> = Some("192.168.1.6".parse().unwrap());
        let got = hub.record_for_path(&path(1), a).unwrap();
        assert_eq!(
            v1::HubRecord::decode(got.as_slice()).unwrap(),
            hub.hub_record().unwrap()
        );
        // The same nonce again: nothing.
        assert_eq!(hub.record_for_path(&path(1), b), None);
        // A wrong tag, another path: nothing.
        let mut wrong = path(2);
        // Flip one hex digit: forcing the last byte to `00` is a no-op when the valid tag already ends in `00`.
        let last = wrong.len() - 1;
        let flipped = if wrong.as_bytes()[last] == b'0' {
            "1"
        } else {
            "0"
        };
        wrong.replace_range(last.., flipped);
        assert_eq!(hub.record_for_path(&wrong, b), None);
        assert_eq!(
            hub.record_for_path("/.well-known/agora/hub-record/x", b),
            None
        );
        // Source a has had one try, then two more are allowed in the window; the fourth is not, even with a right tag.
        assert!(hub.record_for_path(&path(3), a).is_some());
        assert!(hub.record_for_path(&path(4), a).is_some());
        assert_eq!(hub.record_for_path(&path(5), a), None);
        // After a step down, the record it stepped down for.
        hub.step_down(&takeover, "n1", 5).unwrap();
        let c: Option<std::net::IpAddr> = Some("192.168.1.7".parse().unwrap());
        let got = hub.record_for_path(&path(6), c).unwrap();
        assert_eq!(v1::HubRecord::decode(got.as_slice()).unwrap(), takeover);
    }

    fn enroll_frame(code: String, node: &str) -> Frame {
        frame(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                command: Some(command_request::Command::Enroll(v1::EnrollRequest {
                    code,
                    node_id: node.into(),
                    csr_pem: crate::ca::new_device_request().unwrap().1,
                })),
                request_id: "enroll".into(),
                ..Default::default()
            }
            .encode_to_vec(),
        )
    }

    /// What an enrollment attempt on `hub` with `code` is answered, `None` when the connection is closed without one.
    async fn enroll_answer(hub: Arc<Hub>, code: String) -> Option<v1::CommandResponse> {
        let ca = crate::ca::Ca::generate("fixture").unwrap();
        let (client, server) = tokio::io::duplex(8192);
        let first = enroll_frame(code, "fresh");
        let task = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            serve_enroll(conn, &hub, &ca, &Arc::new(Lockout::new()), first).await
        });
        let mut c = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let answer = tokio::time::timeout(Duration::from_secs(10), c.recv())
            .await
            .expect("an answer or a close")
            .ok()
            .flatten()
            .map(|f| v1::CommandResponse::decode(f.payload.as_slice()).unwrap());
        let _ = task.await;
        answer
    }

    fn enrolled(answer: &Option<v1::CommandResponse>) -> bool {
        matches!(
            answer.as_ref().and_then(|a| a.result.as_ref()),
            Some(command_response::Result::Ok(_))
        )
    }

    /// The code still redeems: the refused attempt did not spend it (redeemed here directly, which fences nothing).
    fn code_is_unspent(hub: &Hub, code: &str) {
        let ca = crate::ca::Ca::generate("fixture").unwrap();
        Enrollment::new(hub.store())
            .redeem(
                &ca,
                code,
                "fresh",
                &crate::ca::new_device_request().unwrap().1,
                now_ms(),
            )
            .expect("the refused attempt spent the code");
    }

    /// What a node's one-shot query `command` on `hub` is answered, `None` when the connection is closed without one.
    async fn node_query_answer(
        hub: Arc<Hub>,
        id: crate::tls::NodeIdentity,
        command: command_request::Command,
    ) -> Option<v1::CommandResponse> {
        let ca = crate::ca::Ca::generate("fixture").unwrap();
        let (client, server) = tokio::io::duplex(8192);
        let first = frame(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                command: Some(command),
                request_id: "query".into(),
                ..Default::default()
            }
            .encode_to_vec(),
        );
        let task = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            settings::serve_node_query(conn, &hub, Some(&ca), &id, first).await
        });
        let mut c = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let answer = tokio::time::timeout(Duration::from_secs(10), c.recv())
            .await
            .expect("an answer or a close")
            .ok()
            .flatten()
            .map(|f| v1::CommandResponse::decode(f.payload.as_slice()).unwrap());
        let _ = task.await;
        answer
    }

    /// F2799 (14b): a hub that stepped down, or whose enforced lease lapsed, answers a node's one-shot query (its device list and a
    /// certificate renewal, which would be a certificate of the CA that no longer leads) with the reason, not with the answer. The
    /// node follows the new hub instead. Control: an ordinary hub answers both.
    #[tokio::test]
    async fn a_fenced_hub_answers_no_node_query_and_renews_no_certificate() {
        let ca = crate::ca::Ca::generate("fixture").unwrap();
        let identity = |hub: &Hub, at: u64| {
            let mut enroll = Enrollment::new(hub.store());
            let code = enroll.create_code(at).unwrap();
            let issued = enroll
                .redeem(
                    &ca,
                    &code,
                    "fixture",
                    &crate::ca::new_device_request().unwrap().1,
                    at,
                )
                .unwrap();
            crate::tls::NodeIdentity {
                node_id: "fixture".into(),
                serial_hex: issued.serial_hex,
                not_after_secs: crate::ca::cert_not_after_secs(&issued.cert_pem).unwrap(),
                key_hash: [0; 32],
                from_previous_ca: false,
            }
        };
        let queries = || {
            [
                command_request::Command::DeviceList(v1::DeviceList {}),
                command_request::Command::Renew(v1::RenewRequest {
                    csr_pem: crate::ca::new_device_request().unwrap().1,
                }),
            ]
        };
        let ok = |a: &Option<v1::CommandResponse>| {
            matches!(
                a.as_ref().and_then(|a| a.result.as_ref()),
                Some(command_response::Result::Ok(_))
            )
        };
        // Control: both answered by an ordinary hub (a renewal is only taken in the second half of the certificate's life: its
        // issue time is far enough back).
        let (open_hub, ..) = setup();
        let id = identity(&open_hub, now_ms() - 7_200_000);
        for q in queries() {
            let answer = node_query_answer(Arc::clone(&open_hub), id.clone(), q).await;
            assert!(ok(&answer), "the control was refused: {answer:?}");
        }
        // A hub that stepped down.
        let (hub, _, _, takeover) = setup();
        let id = identity(&hub, now_ms() - 7_200_000);
        assert_eq!(hub.step_down(&takeover, "n1", now_ms()), Ok(true));
        for q in queries() {
            let answer = node_query_answer(Arc::clone(&hub), id.clone(), q).await;
            assert!(!ok(&answer), "a hub that stepped down answered: {answer:?}");
        }
        // A hub whose enforced lease lapsed.
        let (hub, ..) = setup();
        let id = identity(&hub, now_ms() - 7_200_000);
        hub.lease_gate().set(true, false);
        for q in queries() {
            let answer = node_query_answer(Arc::clone(&hub), id.clone(), q).await;
            assert!(
                !ok(&answer),
                "a hub whose lease lapsed answered: {answer:?}"
            );
        }
    }

    /// F2799 (14b): a hub that stepped down refuses a new enrollment, and the code is not spent. Control: an ordinary hub enrolls.
    #[tokio::test]
    async fn a_hub_that_stepped_down_refuses_a_new_enrollment_and_keeps_the_code() {
        let (open_hub, ..) = setup();
        let code = Enrollment::new(open_hub.store())
            .create_code(now_ms())
            .unwrap();
        assert!(enrolled(&enroll_answer(Arc::clone(&open_hub), code).await));
        let (hub, _, _, takeover) = setup();
        let code = Enrollment::new(hub.store()).create_code(now_ms()).unwrap();
        assert_eq!(hub.step_down(&takeover, "n1", now_ms()), Ok(true));
        let answer = enroll_answer(Arc::clone(&hub), code.clone()).await;
        assert!(
            !enrolled(&answer),
            "a hub that stepped down enrolled a machine: {answer:?}"
        );
        code_is_unspent(&hub, &code);
    }

    /// F2799 (14b): the same for a hub whose enforced lease lapsed, until the lease is back.
    #[tokio::test]
    async fn a_hub_whose_lease_lapsed_refuses_a_new_enrollment_until_it_is_back() {
        let (hub, ..) = setup();
        let code = Enrollment::new(hub.store()).create_code(now_ms()).unwrap();
        hub.lease_gate().set(true, false);
        assert!(hub.lease_lapsed(), "the fixture's lease did not lapse");
        let answer = enroll_answer(Arc::clone(&hub), code.clone()).await;
        assert!(
            !enrolled(&answer),
            "a hub whose lease lapsed enrolled a machine: {answer:?}"
        );
        // The lease is back: the same code enrolls.
        hub.lease_gate().set(true, true);
        assert!(enrolled(&enroll_answer(Arc::clone(&hub), code).await));
    }

    async fn node_link(
        hub: &Arc<Hub>,
        node: &'static str,
    ) -> (
        Conn<DuplexStream>,
        tokio::task::JoinHandle<Result<(), ServeError>>,
    ) {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let hub = Arc::clone(hub);
        let task = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let support = Support {
                generations: vec![1],
                capabilities: vec![HUB_RECORD_CAPABILITY.into()],
                required: vec![],
            };
            serve_node(conn, node, &hub, &support).await
        });
        let c = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        (c, task)
    }

    fn hello(epoch: u64, record: Option<v1::HubRecord>) -> Frame {
        frame(
            STREAM_CONTROL,
            kinds::HELLO,
            v1::Hello {
                role: v1::Role::Node as i32,
                protocol_generations: vec![1],
                capabilities: vec![HUB_RECORD_CAPABILITY.into()],
                known_hub_epoch: epoch,
                hub_record: record,
                ..Default::default()
            }
            .encode_to_vec(),
        )
    }

    async fn recv(c: &mut Conn<DuplexStream>) -> Option<Frame> {
        tokio::time::timeout(Duration::from_secs(10), c.recv())
            .await
            .expect("an answer")
            .ok()
            .flatten()
    }

    async fn subscribe_window(hub: &Arc<Hub>) -> Result<(), ServeError> {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let serving = Arc::clone(hub);
        let window = tokio::spawn(async move {
            let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            serve_client(conn, &serving, first).await
        });
        let mut c = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        c.send(&frame(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        ))
        .await
        .unwrap();
        let ended = tokio::time::timeout(Duration::from_millis(500), window).await;
        match ended {
            Ok(r) => r.unwrap(),
            // Still serving: it was not refused.
            Err(_) => Ok(()),
        }
    }

    /// ADR-0086 Amendment E (S4): while its enforced lease has lapsed, the hub refuses a machine's `Hello` and a window's subscribe
    /// with `hub.lease_lapsed`, and serves both again once the lease holds; a machine that shows the takeover still makes it step
    /// down (the proof is read before the lease). An open machine connection ends on the same recheck as a step down's.
    #[tokio::test]
    async fn a_hub_whose_lease_lapsed_refuses_machines_and_windows_until_it_holds_again() {
        let (hub, _, _, takeover) = setup();
        hub.lease_gate().set(true, false);
        assert!(hub.lease_lapsed());
        assert!(!crate::server::node::lease_or_step_down_holds(&hub));
        let (mut n1, t1) = node_link(&hub, "n1").await;
        n1.send(&hello(1, None)).await.unwrap();
        assert!(recv(&mut n1).await.is_none(), "no Welcome");
        assert!(matches!(t1.await.unwrap(),
            Err(ServeError::Protocol(e)) if e.code == ErrorCode::HubLeaseLapsed));
        assert!(matches!(subscribe_window(&hub).await,
            Err(ServeError::Protocol(e)) if e.code == ErrorCode::HubLeaseLapsed));
        // A look that is too old counts as lapsed too (fail closed).
        hub.lease_gate().set(true, true);
        assert!(hub.lease_gate().lapsed_at(
            std::time::Instant::now()
                + std::time::Duration::from_millis(crate::lease_watch::STALE_MS + 1_000)
        ));
        // The lease holds: welcomed, and the window is served.
        hub.lease_gate().set(true, true);
        assert!(!hub.lease_lapsed());
        assert!(crate::server::node::lease_or_step_down_holds(&hub));
        let (mut n2, t2) = node_link(&hub, "n2").await;
        n2.send(&hello(1, None)).await.unwrap();
        assert_eq!(recv(&mut n2).await.unwrap().kind, kinds::WELCOME);
        drop(n2);
        let _ = t2.await;
        assert!(subscribe_window(&hub).await.is_ok());
        // Lapsed again, and a machine shows the takeover: the hub steps down all the same, and the step down's grace lets its record
        // reach the machines first.
        hub.lease_gate().set(true, false);
        let (mut n3, t3) = node_link(&hub, "n3").await;
        n3.send(&hello(2, Some(takeover.clone()))).await.unwrap();
        assert!(recv(&mut n3).await.is_none());
        assert!(matches!(t3.await.unwrap(),
            Err(ServeError::Protocol(e)) if e.code == ErrorCode::HubSuperseded));
        assert_eq!(hub.superseded(), Some(takeover));
        // Within the step down's grace a lapsed hub keeps a machine's open connection, so the record reaches it; after it, not.
        let (other, _, _, takeover) = setup();
        other.lease_gate().set(true, false);
        assert!(!crate::server::node::lease_or_step_down_holds(&other));
        other.step_down(&takeover, "n1", now_ms()).unwrap();
        assert!(crate::server::node::lease_or_step_down_holds(&other));
    }

    /// Over machines' connections: one that shows the takeover makes the hub step down and is refused; one still on epoch 1 gets a
    /// handshake that takes none of its events, the record offered, then the end; a window is refused.
    #[tokio::test]
    async fn a_hub_shown_the_takeover_steps_down_and_hands_the_record_to_machines_behind() {
        let (hub, _, _, takeover) = setup();
        let (mut n1, t1) = node_link(&hub, "n1").await;
        n1.send(&hello(2, Some(takeover.clone()))).await.unwrap();
        assert!(recv(&mut n1).await.is_none());
        assert!(matches!(t1.await.unwrap(),
            Err(ServeError::Protocol(e)) if e.code == ErrorCode::HubSuperseded));
        assert_eq!(hub.superseded(), Some(takeover.clone()));
        // A machine still on epoch 1.
        let (mut n2, t2) = node_link(&hub, "n2").await;
        n2.send(&hello(1, None)).await.unwrap();
        let w = recv(&mut n2).await.unwrap();
        assert_eq!(w.kind, kinds::WELCOME);
        assert_eq!(
            v1::Welcome::decode(w.payload.as_slice()).unwrap().hub_epoch,
            1
        );
        n2.send(&frame(
            STREAM_CONTROL,
            kinds::RESUME,
            v1::Resume::default().encode_to_vec(),
        ))
        .await
        .unwrap();
        assert_eq!(recv(&mut n2).await.unwrap().kind, kinds::RESUME_OK);
        let offer = recv(&mut n2).await.unwrap();
        assert_eq!((offer.stream_id, offer.kind), (STREAM_COMMANDS, 0));
        let req = v1::CommandRequest::decode(offer.payload.as_slice()).unwrap();
        assert!(matches!(req.command,
            Some(command_request::Command::HubRecordOffer(o)) if o.record == Some(takeover.clone())));
        // An event it sends is not taken; its answer ends the connection.
        let event = v1::Event {
            producer_id: "n2".into(),
            seq: 1,
            at_ms: 1,
            body: Some(v1::event::Body::NodeOnline(v1::NodeOnline {
                node_id: "n2".into(),
                ..Default::default()
            })),
        };
        n2.send(&frame(STREAM_EVENTS, kinds::EVENT, event.encode_to_vec()))
            .await
            .unwrap();
        let answer = v1::CommandResponse {
            request_id: req.request_id,
            result: Some(command_response::Result::Ok(v1::CommandOk::default())),
        };
        n2.send(&frame(STREAM_COMMANDS, 1, answer.encode_to_vec()))
            .await
            .unwrap();
        assert!(matches!(t2.await.unwrap(),
            Err(ServeError::Protocol(e)) if e.code == ErrorCode::HubSuperseded));
        use crate::store::EventStore;
        assert!(hub
            .store()
            .events_after(0, 1000)
            .unwrap()
            .iter()
            .all(|e| e.producer != "n2"));
        // A window: refused.
        let (client, server) = tokio::io::duplex(64 * 1024);
        let serving = Arc::clone(&hub);
        let window = tokio::spawn(async move {
            let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            serve_client(conn, &serving, first).await
        });
        let mut c = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        c.send(&frame(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        ))
        .await
        .unwrap();
        assert!(matches!(window.await.unwrap(),
            Err(ServeError::Protocol(e)) if e.code == ErrorCode::HubSuperseded));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod audit_rollup_stop_tests {
    use super::*;
    use crate::audit::{Audit, RollupKey};

    fn key(minute_ms: u64) -> RollupKey {
        RollupKey {
            minute_ms,
            who: "owner".into(),
            session: "s1".into(),
            node: "n1".into(),
            project_id: String::new(),
            agent_id: "a-1".into(),
        }
    }

    /// K14 (agent-113's review): a stop writes the open minute of input, so a hub opened again on the same file has its row; and a
    /// store another process holds does not hold up the stop past its bound (that minute is then lost, as a crash loses it).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stop_writes_the_open_minute_and_a_held_store_does_not_hold_it_up() {
        let dir = std::env::temp_dir().join(format!("agora-rollup-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let minute = now_ms() / 60_000 * 60_000;
        {
            let hub = Arc::new(Hub::open(SqliteStore::open(&path).unwrap()).unwrap());
            for _ in 0..7 {
                hub.audit_rollup_add(key(minute));
            }
            let written =
                flush_audit_rollups_at_stop(Arc::clone(&hub), Duration::from_secs(2)).await;
            assert_eq!(written, Some(1));
            assert_eq!(hub.audit_rollup_open(), 0);
        }
        let reopened = SqliteStore::open(&path).unwrap();
        let rows = Audit::new(&reopened).list(0, None, 10).unwrap();
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(
            (
                rows[0].action.as_str(),
                rows[0].at_ms,
                rows[0].outcome.as_str()
            ),
            ("TerminalInput[count=7]", minute, "ok")
        );
        drop(reopened);

        let hub = Arc::new(Hub::open(SqliteStore::open(&path).unwrap()).unwrap());
        hub.audit_rollup_add(key(minute));
        let holder = rusqlite::Connection::open(&path).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        let asked = std::time::Instant::now();
        let written =
            flush_audit_rollups_at_stop(Arc::clone(&hub), Duration::from_millis(300)).await;
        let took = asked.elapsed();
        assert_eq!(written, None, "the held store answered");
        assert!(took < Duration::from_secs(2), "{took:?}");
        holder.execute_batch("ROLLBACK").unwrap();
        drop(holder);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// ADR-0171 (t-5890 step 2b): a clone's progress lines reach the window session that started it, and no other window.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod clone_progress_tests {
    use super::*;

    fn started(clone_id: &str) -> v1::CommandResponse {
        v1::CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::RepoCloneStarted(v1::RepoCloneStarted {
                    clone_id: clone_id.into(),
                    path: "/work/repo".into(),
                    address: "https://github.com/o/r.git".into(),
                })),
            })),
            ..Default::default()
        }
    }

    fn line(clone_id: &str) -> v1::RepoCloneProgress {
        v1::RepoCloneProgress {
            clone_id: clone_id.into(),
            seq: 1,
            line: "Receiving objects:  50%".into(),
            percent: 50,
            ..Default::default()
        }
    }

    async fn pair() -> (Conn<tokio::io::DuplexStream>, Conn<tokio::io::DuplexStream>) {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let accepting = tokio::spawn(async move {
            agora_protocol::ws::accept_with_token(server)
                .await
                .unwrap()
                .0
        });
        let window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        (window, accepting.await.unwrap())
    }

    /// F2783: a window that leaves while its `RepoClone` is still with the node: the node's answer, a moment later, still makes the hub follow the
    /// clone for the asker, so the asker's other windows get its lines and may stop it. Through `serve_client`, with a node link that answers last.
    #[tokio::test]
    async fn a_clone_answered_after_its_window_left_is_still_followed_by_the_askers_other_windows()
    {
        use crate::router::ToNode;
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let (_registration, mut routed) = hub.router().register_with_capabilities(
            "laptop",
            vec![agora_protocol::handshake::GIT_CLONE_V1.into()],
        );
        // The machine is known to the hub the way a real one is: its own event session says it is online.
        let support = Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let mut session = crate::session::NodeSession::new(hub.store(), "laptop", &support);
        session
            .hello(
                &v1::Hello {
                    role: v1::Role::Node.into(),
                    protocol_generations: vec![1],
                    ..Default::default()
                },
                0,
            )
            .unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        hub.ingest(
            &mut session,
            &v1::Event {
                producer_id: "laptop".into(),
                seq: 1,
                body: Some(v1::event::Body::NodeOnline(v1::NodeOnline {
                    node_id: "laptop".into(),
                    ..Default::default()
                })),
                ..Default::default()
            }
            .encode_to_vec(),
        )
        .unwrap();
        let mut other_window = hub.clone_watch().open("owner");
        let (client, server) = tokio::io::duplex(64 * 1024);
        let serve_hub = Arc::clone(&hub);
        let serving = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            serve_client(
                conn,
                &serve_hub,
                frame(
                    STREAM_EVENTS,
                    kinds::SUBSCRIBE,
                    v1::Subscribe::default().encode_to_vec(),
                ),
            )
            .await
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let ask = v1::CommandRequest {
            request_id: "clone".into(),
            target_node: "laptop".into(),
            command: Some(command_request::Command::RepoClone(v1::RepoClone {
                address: "owner/repo".into(),
                parent: "/work".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        window
            .send(&frame(STREAM_COMMANDS, 0, ask.encode_to_vec()))
            .await
            .unwrap();
        let routed_command = tokio::time::timeout(Duration::from_secs(10), routed.recv())
            .await
            .expect("the command reached the node link");
        let Some(ToNode::Command { reply, .. }) = routed_command else {
            panic!("expected the clone command on the node link")
        };
        // The window leaves before the node answers; the hub is still waiting for the answer.
        drop(window);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            !serving.is_finished(),
            "the hub still waits for the node's answer"
        );
        assert_eq!(hub.clone_watch().watched(), 0);
        assert!(reply.send(started("cl-9-0")).is_ok());
        let _ = tokio::time::timeout(Duration::from_secs(10), serving)
            .await
            .expect("the serve ends once the answer is in");
        assert_eq!(hub.clone_watch().watched(), 1, "the clone is followed");
        // The asker's other window now gets the clone's lines.
        assert!(hub
            .clone_watch()
            .deliver("laptop", line("cl-9-0"), std::time::Instant::now()));
        assert!(other_window.try_next().is_some());
    }

    /// F2783 at the settle level: a window that left still gets the clone followed, the starter noted, the owner's word taken and the dispatch settled
    /// from the node's late answer.
    #[tokio::test]
    async fn finish_unanswered_applies_what_a_late_answer_means_beyond_the_reply() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let inbox = hub.clone_watch().open("owner");
        let (tx_clone, rx_clone) = tokio::sync::oneshot::channel();
        let (tx_launch, rx_launch) = tokio::sync::oneshot::channel();
        assert!(tx_clone.send(started("cl-7-0")).is_ok());
        assert!(tx_launch
            .send(v1::CommandResponse {
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::AgentLaunch(v1::AgentLaunchResult {
                        agent_id: "a-1".into(),
                        ..Default::default()
                    })),
                })),
                ..Default::default()
            })
            .is_ok());
        let item = |id: &str, reply, clone_session, starter| Inflight {
            client_request_id: id.into(),
            node: "laptop".into(),
            relay: None,
            audit: Record::None,
            fresh_command: true,
            approval_decision: None,
            reply,
            answered: None,
            deadline: tokio::time::Instant::now() + Duration::from_secs(5),
            confined: None,
            dispatch_ref: None,
            starter,
            clone_session,
            quota_word: None,
            github_prepare: None,
            rollup: None,
            grant_check: None,
            image_read: false,
        };
        finish_unanswered(
            &hub,
            vec![
                item("clone", rx_clone, Some(inbox.key()), None),
                item("launch", rx_launch, None, hub.starter("owner")),
            ],
        )
        .await;
        assert_eq!(hub.clone_watch().watched(), 1);
        assert_eq!(hub.started_by("laptop", "a-1").as_deref(), Some("owner"));
        drop(inbox);
    }

    /// The node's answer to a session's `RepoClone` makes that session follow the clone; its lines go there, named as the link's node.
    #[tokio::test]
    async fn the_session_that_started_a_clone_follows_it_until_it_ends() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let mut mine = hub.clone_watch().open("owner");
        let mut other = hub.clone_watch().open("member");
        let (send, reply) = tokio::sync::oneshot::channel();
        assert!(send.send(started("cl-1-0")).is_ok());
        let mut inflight = vec![Inflight {
            client_request_id: "clone".into(),
            node: "laptop".into(),
            relay: None,
            audit: Record::None,
            fresh_command: true,
            approval_decision: None,
            reply,
            answered: None,
            deadline: tokio::time::Instant::now() + Duration::from_secs(5),
            confined: None,
            dispatch_ref: None,
            starter: None,
            clone_session: Some(mine.key()),
            quota_word: None,
            github_prepare: None,
            rollup: None,
            grant_check: None,
            image_read: false,
        }];
        let (_window, mut conn) = pair().await;
        let access = || None;
        answer_ready(&mut conn, &mut inflight, &hub, None, &access)
            .await
            .unwrap();
        assert!(inflight.is_empty());
        let now = std::time::Instant::now();
        assert!(hub.clone_watch().deliver("laptop", line("cl-1-0"), now));
        let got = mine.try_next().expect("the line");
        assert_eq!(
            (got.node_id.as_str(), got.clone_id.as_str()),
            ("laptop", "cl-1-0")
        );
        assert!(other.try_next().is_none());
        // Another machine cannot speak for this clone.
        assert!(!hub.clone_watch().deliver(
            "desk",
            line("cl-1-0"),
            now + crate::clone_watch::LINE_GAP
        ));
        // Its end closes it (the event's hook: `hub::tests`).
        hub.clone_watch().finished("laptop", "cl-1-0");
        assert_eq!(hub.clone_watch().watched(), 0);
    }

    /// A member's window is refused a clone into a folder outside their projects (t-5890 step 3; here the hub knows no folder of
    /// theirs at all), so it follows none and is sent no line, even one for a clone another session follows.
    #[tokio::test]
    async fn a_members_window_never_receives_a_clone_line() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let owner_session = hub.clone_watch().open("owner");
        hub.clone_watch().watch(
            "laptop",
            "cl-1-0",
            owner_session.key(),
            std::time::Instant::now(),
        );
        let (client, server) = tokio::io::duplex(64 * 1024);
        let serve_hub = Arc::clone(&hub);
        let _serving = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let access = || {
                Some(crate::users::Access {
                    role: crate::users::Role::Member,
                    user: "member".into(),
                    projects: Some(["laptop/visible".into()].into_iter().collect()),
                    session: String::new(),
                    session_key: None,
                })
            };
            serve_client_loop(
                conn,
                &serve_hub,
                frame(
                    STREAM_EVENTS,
                    kinds::SUBSCRIBE,
                    v1::Subscribe::default().encode_to_vec(),
                ),
                &access,
                &mut Vec::new(),
            )
            .await
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let ask = v1::CommandRequest {
            request_id: "clone".into(),
            target_node: "laptop".into(),
            command: Some(command_request::Command::RepoClone(v1::RepoClone {
                address: "owner/repo".into(),
                parent: "/work".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        window
            .send(&frame(STREAM_COMMANDS, 0, ask.encode_to_vec()))
            .await
            .unwrap();
        let mut refused = false;
        let mut lines = 0;
        let until = tokio::time::Instant::now() + Duration::from_secs(3);
        while let Ok(Ok(Some(f))) = tokio::time::timeout_at(until, window.recv()).await {
            if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                let r = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                assert!(
                    matches!(&r.result, Some(command_response::Result::Err(e)) if e.code == "auth.forbidden"),
                    "{r:?}"
                );
                refused = true;
                // The owner's clone sends lines now; none reaches this window.
                for n in 0..3u32 {
                    hub.clone_watch().deliver(
                        "laptop",
                        line("cl-1-0"),
                        std::time::Instant::now() + crate::clone_watch::LINE_GAP * (n + 1),
                    );
                }
            }
            if (f.stream_id, f.kind) == (STREAM_EVENTS, kinds::REPO_CLONE_PROGRESS) {
                lines += 1;
            }
        }
        assert!(refused, "the member's clone was answered");
        assert_eq!(lines, 0);
        assert_eq!(
            hub.clone_watch().watched(),
            1,
            "only the owner's clone is followed"
        );
        drop(owner_session);
        assert_eq!(
            hub.clone_watch().watched(),
            1,
            "a clone stays its asker's when the asking session closes (t-6143)"
        );
    }
    /// ADR-0171 decision 5 (t-5890 step 3, t-6143): a machine stops a clone by its id alone, so a member's window may stop only a clone
    /// its own person asked for, from any of their windows (here one already closed, as after a reload). Another person's clone (the
    /// owner's here) and an id the hub does not follow are refused at the hub, never sent to the machine.
    #[tokio::test]
    async fn a_members_window_stops_no_clone_it_did_not_ask_for() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let owner_session = hub.clone_watch().open("owner");
        hub.clone_watch().watch(
            "laptop",
            "cl-1-0",
            owner_session.key(),
            std::time::Instant::now(),
        );
        let (client, server) = tokio::io::duplex(64 * 1024);
        let serve_hub = Arc::clone(&hub);
        let _serving = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let access = || {
                Some(crate::users::Access {
                    role: crate::users::Role::Member,
                    user: "member".into(),
                    projects: Some(["laptop/visible".into()].into_iter().collect()),
                    session: String::new(),
                    session_key: None,
                })
            };
            serve_client_loop(
                conn,
                &serve_hub,
                frame(
                    STREAM_EVENTS,
                    kinds::SUBSCRIBE,
                    v1::Subscribe::default().encode_to_vec(),
                ),
                &access,
                &mut Vec::new(),
            )
            .await
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        for (n, id) in ["cl-1-0", "cl-9-9"].into_iter().enumerate() {
            let ask = v1::CommandRequest {
                request_id: format!("cancel-{n}"),
                target_node: "laptop".into(),
                command: Some(command_request::Command::RepoCloneCancel(
                    v1::RepoCloneCancel {
                        clone_id: id.into(),
                    },
                )),
                ..Default::default()
            };
            window
                .send(&frame(STREAM_COMMANDS, 0, ask.encode_to_vec()))
                .await
                .unwrap();
            let until = tokio::time::Instant::now() + Duration::from_secs(3);
            let answer = loop {
                let Ok(Ok(Some(f))) = tokio::time::timeout_at(until, window.recv()).await else {
                    panic!("no answer to the cancel of {id}");
                };
                if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                    break v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                }
            };
            assert!(
                matches!(&answer.result, Some(command_response::Result::Err(e))
                    if e.code == "auth.forbidden"
                        && format!("{:?}", e.params.get("action")).contains("\"RepoCloneCancel\"")),
                "{id}: {answer:?}"
            );
        }
        // Its own clone, asked for in another window of the same person that has since closed, is passed on to the machine (no
        // machine is connected here, so the answer is not the hub's refusal).
        let until = tokio::time::Instant::now() + Duration::from_secs(3);
        let first = hub.clone_watch().open("member");
        hub.clone_watch()
            .watch("laptop", "cl-5-0", first.key(), std::time::Instant::now());
        drop(first);
        let ask = v1::CommandRequest {
            request_id: "cancel-own".into(),
            target_node: "laptop".into(),
            command: Some(command_request::Command::RepoCloneCancel(
                v1::RepoCloneCancel {
                    clone_id: "cl-5-0".into(),
                },
            )),
            ..Default::default()
        };
        window
            .send(&frame(STREAM_COMMANDS, 0, ask.encode_to_vec()))
            .await
            .unwrap();
        let answer = loop {
            let Ok(Ok(Some(f))) =
                tokio::time::timeout_at(until + Duration::from_secs(30), window.recv()).await
            else {
                panic!("no answer to the cancel of its own clone");
            };
            if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                break v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
            }
        };
        assert!(
            !matches!(&answer.result, Some(command_response::Result::Err(e)) if e.code == "auth.forbidden"),
            "{answer:?}"
        );
        // The owner's clone is still followed: the member's cancel did not reach it.
        assert!(hub
            .clone_watch()
            .asked_by("laptop", "cl-1-0", "owner", std::time::Instant::now()));
    }

    /// t-6143: the owner's full window stops any clone; a stop of another person's clone names that person in its audit row.
    #[tokio::test]
    async fn the_owner_stopping_a_members_clone_is_audited_with_the_asker() {
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let member = hub.clone_watch().open("member");
        let t = std::time::Instant::now();
        hub.clone_watch().watch("laptop", "cl-1-0", member.key(), t);
        let (client, server) = tokio::io::duplex(64 * 1024);
        let serve_hub = Arc::clone(&hub);
        let _serving = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let access = || {
                Some(crate::users::Access {
                    role: crate::users::Role::Owner,
                    user: "owner".into(),
                    projects: None,
                    session: String::new(),
                    session_key: None,
                })
            };
            serve_client_loop(
                conn,
                &serve_hub,
                frame(
                    STREAM_EVENTS,
                    kinds::SUBSCRIBE,
                    v1::Subscribe::default().encode_to_vec(),
                ),
                &access,
                &mut Vec::new(),
            )
            .await
        });
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let own = hub.clone_watch().open("owner");
        hub.clone_watch().watch("laptop", "cl-2-0", own.key(), t);
        for (n, id) in ["cl-1-0", "cl-2-0"].into_iter().enumerate() {
            let ask = v1::CommandRequest {
                request_id: format!("cancel-{n}"),
                target_node: "laptop".into(),
                command: Some(command_request::Command::RepoCloneCancel(
                    v1::RepoCloneCancel {
                        clone_id: id.into(),
                    },
                )),
                ..Default::default()
            };
            window
                .send(&frame(STREAM_COMMANDS, 0, ask.encode_to_vec()))
                .await
                .unwrap();
            let until = tokio::time::Instant::now() + Duration::from_secs(30);
            let answer = loop {
                let Ok(Ok(Some(f))) = tokio::time::timeout_at(until, window.recv()).await else {
                    panic!("no answer to the cancel of {id}");
                };
                if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                    break v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                }
            };
            assert!(
                !matches!(&answer.result, Some(command_response::Result::Err(e)) if e.code == "auth.forbidden"),
                "{id}: {answer:?}"
            );
        }
        let actions: Vec<String> = crate::audit::Audit::new(hub.store())
            .list(0, Some("owner"), 50)
            .unwrap()
            .into_iter()
            .map(|e| e.action)
            .filter(|a| a.starts_with("RepoCloneCancel"))
            .collect();
        assert_eq!(
            actions,
            ["RepoCloneCancel[asker=member]", "RepoCloneCancel"],
            "the member's clone names its asker; the owner's own does not"
        );
        drop(own);
    }

    #[tokio::test]
    async fn f2717_scoped_owner_cannot_list_releases() {
        use crate::users::{Access, Role};
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let scoped = Access {
            role: Role::Owner,
            user: "scoped-owner".into(),
            projects: Some(vec!["p1".into()].into_iter().collect()),
            session: "s-scoped".into(),
            session_key: None,
        };
        let unscoped = Access {
            role: Role::Owner,
            user: "owner".into(),
            projects: None,
            session: "s-owner".into(),
            session_key: None,
        };

        let send_release_list = |access: Access| {
            let hub = Arc::clone(&hub);
            async move {
                let (client_io, server_io) = tokio::io::duplex(64 * 1024);
                let srv = tokio::spawn(async move {
                    let mut conn = agora_protocol::ws::accept(server_io).await.unwrap();
                    let first = conn.recv().await.unwrap().unwrap();
                    let _ = serve_client_as(conn, &hub, first, &|| Some(access.clone())).await;
                });
                let mut cli =
                    agora_protocol::ws::connect_with_token(client_io, "ws://localhost/", "t")
                        .await
                        .unwrap();
                cli.send(&Frame {
                    stream_id: STREAM_EVENTS,
                    kind: kinds::SUBSCRIBE,
                    seq: None,
                    payload: v1::Subscribe::default().encode_to_vec(),
                })
                .await
                .unwrap();
                cli.send(&Frame {
                    stream_id: STREAM_COMMANDS,
                    kind: 0,
                    seq: None,
                    payload: v1::CommandRequest {
                        request_id: "r1".into(),
                        command: Some(command_request::Command::ReleaseList(
                            v1::ReleaseList::default(),
                        )),
                        ..Default::default()
                    }
                    .encode_to_vec(),
                })
                .await
                .unwrap();
                let mut code = None;
                for _ in 0..20 {
                    let Ok(Some(frame)) = cli.recv().await else {
                        break;
                    };
                    if frame.stream_id == STREAM_COMMANDS {
                        if let Ok(resp) = v1::CommandResponse::decode(frame.payload.as_slice()) {
                            if resp.request_id == "r1" {
                                code = match resp.result {
                                    Some(command_response::Result::Err(e)) => Some(e.code),
                                    Some(command_response::Result::Ok(_)) => Some("ok".into()),
                                    None => None,
                                };
                                break;
                            }
                        }
                    }
                }
                drop(cli);
                srv.abort();
                code
            }
        };

        assert_eq!(
            send_release_list(scoped).await.as_deref(),
            Some("auth.forbidden")
        );
        assert_ne!(
            send_release_list(unscoped).await.as_deref(),
            Some("auth.forbidden")
        );
    }
}
