use super::*;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(super) mod hub_tests {
    use super::*;
    use agora_protocol::handshake::Support;
    use agora_protocol::v1::{AgentStarted, Hello, NodeOnline, Resume, Role};

    /// Every open card of project `p` put into To do, as a person does: an agent's new card starts in the Backlog, where no flow takes it.
    pub(in crate::hub) fn all_to_do(hub: &Hub, now_ms: u64) {
        let open: Vec<String> = hub
            .view()
            .0
            .tasks
            .iter()
            .filter(|(key, t)| key.starts_with("p/") && !t.done && t.owner.is_empty())
            .map(|(key, _)| key["p/".len()..].to_string())
            .collect();
        for task_id in open {
            to_do(hub, &task_id, now_ms);
        }
    }

    /// One card of project `p` put into To do by a person.
    pub(in crate::hub) fn to_do(hub: &Hub, task_id: &str, now_ms: u64) {
        use agora_protocol::v1;
        hub.board_edit(
            "owner",
            v1::BoardEdit {
                project_id: "p".into(),
                edit: Some(v1::board_edit::Edit::Change(v1::BoardTaskChange {
                    task_id: task_id.to_owned(),
                    stage: Some(v1::TaskStage::Todo as i32),
                    ..Default::default()
                })),
            },
            now_ms,
        )
        .unwrap();
    }

    /// K18: the machine's report of a signed decision is taken only for a request the view holds undecided for that machine.
    #[test]
    fn a_reported_decision_is_taken_only_for_an_undecided_request_of_that_machine() {
        use agora_protocol::v1::{ApprovalRequested, ApprovalResolved};
        let mut view = View::default();
        let at = |producer: &str, body: Body| Event {
            producer_id: producer.into(),
            seq: 1,
            at_ms: 7,
            body: Some(body),
        };
        view.apply(&at(
            "n1",
            Body::AgentStarted(AgentStarted {
                agent_id: "a".into(),
                node_id: "n1".into(),
                project_id: "p".into(),
                ..Default::default()
            }),
        ));
        view.apply(&at(
            "n1",
            Body::ApprovalRequested(ApprovalRequested {
                approval_id: "ap".into(),
                agent_id: "a".into(),
                action: "bash".into(),
                ..Default::default()
            }),
        ));
        let resolved = |signer: &str, id: &str| {
            Body::ApprovalResolved(ApprovalResolved {
                approval_id: id.into(),
                approved: false,
                signer_device_id: signer.into(),
                ..Default::default()
            })
        };
        let (key, report) = reported_decision(&view, &at("n1", resolved("phone", "ap"))).unwrap();
        assert_eq!(key, "n1/ap");
        assert_eq!(
            (
                report.node.as_str(),
                report.agent_id.as_str(),
                report.project_id.as_str(),
                report.signer_device_id.as_str(),
                report.at_ms
            ),
            ("n1", "a", "p", "phone", 7)
        );
        // Nobody signed it, another machine says it, or an unknown request: nothing.
        assert!(reported_decision(&view, &at("n1", resolved("", "ap"))).is_none());
        assert!(reported_decision(&view, &at("n2", resolved("phone", "ap"))).is_none());
        assert!(reported_decision(&view, &at("n1", resolved("phone", "nope"))).is_none());
        // Already decided: said again, it is nothing.
        view.apply(&at("n1", resolved("phone", "ap")));
        assert!(reported_decision(&view, &at("n1", resolved("phone", "ap"))).is_none());
    }

    #[test]
    fn agent_starts_are_audited_once_with_the_asking_agent() {
        use agora_protocol::v1::{AgentStartRefused, ApprovalRequested, ApprovalResolved};
        let mut view = View::default();
        let at = |body: Body| Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 5,
            body: Some(body),
        };
        let asked = at(Body::ApprovalRequested(ApprovalRequested {
            approval_id: "ap-1".into(),
            agent_id: "a".into(),
            action: "agent.start".into(),
            detail: "{}".into(),
            expires_at_ms: 9,
            ..Default::default()
        }));
        let row = spawn_audit(&view, &asked).unwrap();
        assert_eq!(
            (row.0.as_str(), row.1.as_str(), row.3.as_str()),
            ("n1/a", "agent.start.asked", "ap-1")
        );
        view.apply(&asked);
        let decided = at(Body::ApprovalResolved(ApprovalResolved {
            approval_id: "ap-1".into(),
            approved: true,
            signer_device_id: "phone".into(),
            helper_grant: 3,
            helpers_may_start: false,
            ..Default::default()
        }));
        let row = spawn_audit(&view, &decided).unwrap();
        assert_eq!(
            (row.0.as_str(), row.3.as_str()),
            ("n1/a", "approved:phone:grant=3:nested=false")
        );
        // #1150 (review of #1234, F2): the request stated again after its decision (a late re-announcement) is no second "asked".
        view.apply(&decided);
        assert!(spawn_audit(&view, &asked).is_none());
        let refused = at(Body::AgentStartRefused(AgentStartRefused {
            agent_id: "a".into(),
            kind: "codex".into(),
            folder: "/w".into(),
            code: "mesh.helper_limit".into(),
            detail: String::new(),
        }));
        assert_eq!(spawn_audit(&view, &refused).unwrap().3, "mesh.helper_limit");
        // t-5916: a start grant's refusal names the param that decided it; a detail that is not a word is left out.
        for (detail, outcome) in [
            ("project_hour", "agent.start_quota:project_hour"),
            ("", "agent.start_quota"),
            ("Plan Hour", "agent.start_quota"),
            (&"x".repeat(33)[..], "agent.start_quota"),
        ] {
            let refused = at(Body::AgentStartRefused(AgentStartRefused {
                agent_id: "a".into(),
                kind: "codex".into(),
                folder: "/w".into(),
                code: "agent.start_quota".into(),
                detail: detail.into(),
            }));
            assert_eq!(spawn_audit(&view, &refused).unwrap().3, outcome, "{detail}");
        }
        let started = at(Body::AgentStarted(AgentStarted {
            first_run_id: Vec::new(),
            start_grant_id: String::new(),
            parent_run_id: Vec::new(),
            resume_permission_reason: None,
            account_id: String::new(),
            confinement: String::new(),
            confinement_on_restart: String::new(),
            shared_items: Vec::new(),
            launch_settings: Vec::new(),
            run_id: Vec::new(),
            agent_id: "b".into(),
            project_id: "p".into(),
            node_id: "n1".into(),
            worktree_id: String::new(),
            kind: "codex".into(),
            level: 1,
            parent_agent_id: "a".into(),
            same_process: false,
            launch_options: Vec::new(),
            skips_permissions: false,
            grant_id: String::new(),
            parent_node_id: String::new(),
            parent_node_agent_id: String::new(),
            kept: 0,
        }));
        let row = spawn_audit(&view, &started).unwrap();
        assert_eq!((row.0.as_str(), row.3.as_str()), ("n1/a", "ok:n1/b"));
        view.apply(&started);
        // Said again (a restart or a resync): not a new start.
        assert!(spawn_audit(&view, &started).is_none());
    }

    #[test]
    fn a_start_that_does_not_ask_is_audited_once_with_its_options() {
        let mut view = crate::projection::View::default();
        let at = |body| Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 7,
            body: Some(body),
        };
        let started = |skips, options: &[&str]| {
            at(Body::AgentStarted(AgentStarted {
                first_run_id: Vec::new(),
                start_grant_id: String::new(),
                parent_run_id: Vec::new(),
                resume_permission_reason: None,
                account_id: String::new(),
                confinement: String::new(),
                confinement_on_restart: String::new(),
                shared_items: Vec::new(),
                launch_settings: Vec::new(),
                run_id: Vec::new(),
                agent_id: "c".into(),
                project_id: "p".into(),
                node_id: "n1".into(),
                worktree_id: String::new(),
                kind: "codex".into(),
                level: 1,
                parent_agent_id: String::new(),
                same_process: false,
                launch_options: options.iter().map(|o| (*o).to_string()).collect(),
                skips_permissions: skips,
                grant_id: String::new(),
                parent_node_id: String::new(),
                parent_node_agent_id: String::new(),
                kept: 0,
            }))
        };
        assert!(spawn_audit(&view, &started(false, &[])).is_none());
        assert!(spawn_audit(&view, &started(false, &["resume-last"])).is_none());
        let skip = started(true, &["skip-permissions"]);
        let row = spawn_audit(&view, &skip).unwrap();
        assert_eq!(
            (row.0.as_str(), row.1.as_str(), row.3.as_str()),
            (
                "n1/c",
                "agent.launch_options",
                "skips_permissions:skip-permissions"
            )
        );
        view.apply(&skip);
        assert!(spawn_audit(&view, &skip).is_none());
    }

    fn support() -> Support {
        Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        }
    }

    fn hello() -> Hello {
        Hello {
            known_hub_epoch: 0,
            role: Role::Node as i32,
            protocol_generations: vec![1],
            capabilities: vec![],
            build: "t".into(),
            locale: None,
            hub_record: None,
        }
    }

    fn open_session<'a>(
        hub: &'a Hub,
        sup: &'a Support,
        node: &str,
    ) -> NodeSession<&'a SqliteStore> {
        let mut s = NodeSession::new(hub.store(), node, sup);
        s.hello(&hello(), 0).unwrap();
        s.resume(&Resume::default()).unwrap();
        s
    }

    fn online(node: &str, seq: u64) -> Vec<u8> {
        Event {
            producer_id: node.into(),
            seq,
            at_ms: seq,
            body: Some(Body::NodeOnline(NodeOnline {
                missing_projects: Vec::new(),
                root_step_build: String::new(),
                root_step_command: String::new(),
                agent_namespaces: String::new(),
                agent_namespaces_fix: String::new(),
                release_target: String::new(),
                update_channel: String::new(),
                update_auto: String::new(),
                update_auto_off: String::new(),
                process_run_id: String::new(),
                node_id: node.into(),
                hostname: "h".into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
                confinement_sockets: String::new(),
                confinement_offline: String::new(),
            })),
        }
        .encode_to_vec()
    }

    fn agent(node: &str, seq: u64, id: &str) -> Vec<u8> {
        Event {
            producer_id: node.into(),
            seq,
            at_ms: seq,
            body: Some(Body::AgentStarted(AgentStarted {
                first_run_id: Vec::new(),
                start_grant_id: String::new(),
                parent_run_id: Vec::new(),
                resume_permission_reason: None,
                account_id: String::new(),
                confinement: String::new(),
                confinement_on_restart: String::new(),
                shared_items: Vec::new(),
                launch_settings: Vec::new(),
                run_id: Vec::new(),
                agent_id: id.into(),
                project_id: "p".into(),
                node_id: node.into(),
                worktree_id: "w".into(),
                kind: "shell".into(),
                level: 2,
                parent_agent_id: String::new(),
                same_process: false,
                launch_options: Vec::new(),
                skips_permissions: false,
                grant_id: String::new(),
                parent_node_id: String::new(),
                parent_node_agent_id: String::new(),
                kept: 0,
            })),
        }
        .encode_to_vec()
    }

    fn hub() -> Hub {
        Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()
    }

    /// ADR-0171 (t-5890 step 2b): a node's `RepoCloneFinished` ends the hub's following of that clone, for that node only.
    #[test]
    fn a_finished_clone_is_no_longer_followed() {
        let (hub, support) = (hub(), support());
        let session = hub.clone_watch().open("owner");
        let t = std::time::Instant::now();
        hub.clone_watch().watch("n1", "cl-1-0", session.key(), t);
        hub.clone_watch().watch("n2", "cl-1-0", session.key(), t);
        let mut bound = open_session(&hub, &support, "n1");
        hub.ingest(&mut bound, &online("n1", 1)).unwrap();
        let finished = Event {
            producer_id: "n1".into(),
            seq: 2,
            at_ms: 2,
            body: Some(Body::RepoCloneFinished(
                agora_protocol::v1::RepoCloneFinished {
                    clone_id: "cl-1-0".into(),
                    node_id: "n1".into(),
                    ..Default::default()
                },
            )),
        }
        .encode_to_vec();
        hub.ingest(&mut bound, &finished).unwrap();
        assert_eq!(
            hub.clone_watch().watched(),
            1,
            "n2's clone of the same id is still followed"
        );
    }

    #[test]
    fn github_investigation_reuses_one_active_task_and_commits_its_reference_atomically() {
        use agora_protocol::v1 as v;
        let (hub, support) = (hub(), support());
        let now = crate::server::now_ms() + crate::board::JOIN_WAIT_MS + 100;
        let payload = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: 0,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let checkout = |node: &str| {
            payload(
                node,
                2,
                Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                }),
            )
        };
        let mut bound = open_session(&hub, &support, "n1");
        hub.ingest(&mut bound, &online("n1", 1)).unwrap();
        hub.ingest(&mut bound, &checkout("n1")).unwrap();
        hub.ingest(
            &mut bound,
            &payload(
                "n1",
                3,
                Body::GithubStateReported(v::GitHubStateReported {
                    project_id: "p".into(),
                    repository_id: 33,
                    repository: "owner/repo".into(),
                    checked_at_ms: 10,
                    state: v::GitHubPollState::Current.into(),
                    issues: vec![v::GitHubItem {
                        number: 7,
                        title: "untrusted provider title".into(),
                        ..Default::default()
                    }],
                    pull_requests: vec![v::GitHubItem {
                        number: 8,
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            ),
        )
        .unwrap();
        let request = v::ProjectGitHubInvestigate {
            project_id: "p".into(),
            repository_id: 33,
            number: 7,
            kind: v::GitHubItemKind::Issue.into(),
        };
        assert_eq!(
            hub.github_investigate(&request, now).unwrap_err().code,
            agora_protocol::ErrorCode::BoardUnavailable
        );
        let mut other = open_session(&hub, &support, "n2");
        hub.ingest(&mut other, &online("n2", 1)).unwrap();
        hub.ingest(&mut other, &checkout("n2")).unwrap();
        let wrong_kind = v::ProjectGitHubInvestigate {
            number: 8,
            ..request.clone()
        };
        assert_eq!(
            hub.github_investigate(&wrong_kind, now).unwrap_err(),
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                .with("field", "number")
        );
        hub.store().lock().unwrap().execute_batch("CREATE TRIGGER fail_github BEFORE INSERT ON settings
            WHEN NEW.key LIKE 'github.investigation.source.%' BEGIN SELECT RAISE(FAIL, 'test fault'); END;").unwrap();
        assert_eq!(
            hub.github_investigate(&request, now).unwrap_err().code,
            agora_protocol::ErrorCode::Internal
        );
        assert!(hub.view().0.tasks.is_empty());
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_github;")
            .unwrap();
        let id = hub.github_investigate(&request, now).unwrap();
        assert_eq!(hub.github_investigate(&request, now).unwrap(), id);
        let (view, _) = hub.view();
        assert_eq!(view.tasks.len(), 1);
        assert_eq!(view.tasks[&format!("p/{id}")].title, "owner/repo#7");
        let source = hub
            .store()
            .setting(&format!("github.investigation.source.p/{id}"))
            .unwrap()
            .unwrap();
        assert_eq!(
            v::ProjectGitHubInvestigate::decode(&*source).unwrap(),
            request
        );
        let snapshot = String::from_utf8(hub.boards.snapshot("p", now).unwrap()).unwrap();
        assert!(snapshot.contains("https://github.com/owner/repo/issues/7"));
        assert!(!snapshot.contains("untrusted provider title"));

        let mut started = Event::decode(agent("n2", 3, "investigator").as_slice()).unwrap();
        let Some(Body::AgentStarted(run)) = &mut started.body else {
            panic!("expected start");
        };
        run.run_id = vec![2; 16];
        hub.ingest(&mut other, &started.encode_to_vec()).unwrap();
        let claim = v::BoardCall {
            from_agent: "investigator".into(),
            project_id: "p".into(),
            tool: "task_claim".into(),
            arguments_json: serde_json::json!({"task_id": id}).to_string(),
            ..Default::default()
        };
        let result = board_result(hub.board_call("n2", &claim, now));
        assert_eq!(result["ok"], true);
        assert_eq!(
            hub.view().0.tasks[&format!("p/{id}")].owner,
            "n2/investigator"
        );
        assert_eq!(hub.github_investigate(&request, now).unwrap(), id);

        let queue = v::ProjectGitHubDrafts {
            project_id: "p".into(),
            repository_id: 33,
            binding_node_id: "n1".into(),
            ..Default::default()
        };
        let report = |run: u8, arguments: serde_json::Value| v::BoardCall {
            tool: agora_mesh::mcp::GITHUB_REPORT_TOOL.into(),
            arguments_json: arguments.to_string(),
            reporting_run_id: vec![run; 16],
            ..claim.clone()
        };
        let good = serde_json::json!({
            "task_id": id, "summary": "Reproduced the reported behavior.",
            "refs": ["src/main.rs"], "operation": "issue_comment", "text": "First line.\nSecond line."
        });
        let mut override_target = good.clone();
        override_target["number"] = 8.into();
        let mut wrong_operation = good.clone();
        wrong_operation["operation"] = "pull_approve".into();
        for (node, call, field) in [
            ("n1", report(2, good.clone()), "reporting_run_id"),
            ("n2", report(1, good.clone()), "reporting_run_id"),
            ("n2", report(2, override_target), "arguments"),
            ("n2", report(2, wrong_operation), "operation"),
        ] {
            let crate::board::Verdict::Done {
                result,
                is_error: true,
            } = hub.board_call(node, &call, now).verdict
            else {
                panic!("invalid report must be refused");
            };
            let error: serde_json::Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(error["error"]["params"]["field"], field);
        }
        for (field, text, position) in [
            ("summary", "éα\u{202e}review", 2),
            ("text", "é\u{200b}review", 1),
        ] {
            let mut hidden = good.clone();
            hidden[field] = text.into();
            let crate::board::Verdict::Done {
                result,
                is_error: true,
            } = hub.board_call("n2", &report(2, hidden), now).verdict
            else {
                panic!("agent report containing hidden characters must be refused");
            };
            let error: serde_json::Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(error["error"]["code"], "protocol.invalid_message");
            assert_eq!(error["error"]["params"]["field"], field);
            assert_eq!(error["error"]["params"]["position"], position);
            assert!(!hub.view().0.tasks[&format!("p/{id}")].done);
            assert!(hub.github_drafts(&queue).unwrap().drafts.is_empty());
        }
        let call = report(2, good);
        let still_claimed = || {
            let task = &hub.view().0.tasks[&format!("p/{id}")];
            assert!(!task.done);
            assert_eq!(task.owner, "n2/investigator");
            assert!(hub.github_drafts(&queue).unwrap().drafts.is_empty());
        };
        still_claimed();
        hub.store()
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER fail_github_draft BEFORE INSERT ON settings
            WHEN NEW.key LIKE 'github.drafts.%' BEGIN SELECT RAISE(FAIL, 'test fault'); END;",
            )
            .unwrap();
        assert!(matches!(
            hub.board_call("n2", &call, now).verdict,
            crate::board::Verdict::Invalid(_)
        ));
        still_claimed();
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_github_draft;")
            .unwrap();

        assert_eq!(board_result(hub.board_call("n2", &call, now))["ok"], true);
        let drafts = hub.github_drafts(&queue).unwrap().drafts;
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].investigation_task_id, id);
        let input = drafts[0].input.as_ref().unwrap();
        assert_eq!(input.kind(), v::GitHubItemKind::Issue);
        assert_eq!(input.number, 7);
        assert_eq!(input.operation(), v::GitHubActionOperation::IssueComment);
        assert_eq!(input.text, "First line.\nSecond line.");
        assert!(hub.view().0.tasks[&format!("p/{id}")].done);
        assert!(matches!(
            hub.board_call("n2", &call, now).verdict,
            crate::board::Verdict::Done { is_error: true, .. }
        ));
        assert_eq!(hub.github_drafts(&queue).unwrap().drafts, drafts);

        let text = "Owner\u{200b} comment.";
        let owner = v::ProjectGitHubDrafts {
            change: Some(v::project_git_hub_drafts::Change::Create(
                v::GitHubActionDraftInput {
                    text: text.into(),
                    ..input.clone()
                },
            )),
            ..queue.clone()
        };
        let queue = hub.github_drafts(&owner).unwrap();
        assert_eq!(queue.drafts.len(), 2);
        assert!(queue.drafts[1].investigation_task_id.is_empty());
        assert_eq!(queue.drafts[1].input.as_ref().unwrap().text, text);
    }

    /// t-6375 (RM-66): a machine that still writes a project's board as its own writes its team, even when the hub has a board of the
    /// project too: the owner's change naming that machine (by target or by its agent) and a grant's end are left to it, so the window's
    /// version and the writer's are one. The hub answers again once that board is handed to it, and for an agent of another machine.
    #[test]
    fn a_team_a_machine_still_writes_is_left_to_it_while_the_hub_has_a_board_too() {
        use agora_protocol::v1 as v;
        let (hub, support) = (hub(), support());
        let now = crate::server::now_ms() + crate::board::JOIN_WAIT_MS + 100;
        let event = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let checkout = |node: &str| {
            Body::CheckoutDiscovered(v::CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            })
        };
        let local_board = |state: v::LocalTaskBoardState, revision| {
            Body::LocalTaskBoardChanged(v::LocalTaskBoardChanged {
                team_only: true,
                project_id: "p".into(),
                revision,
                state: state as i32,
                task: None,
            })
        };
        let (mut n1, mut n2) = (
            open_session(&hub, &support, "n1"),
            open_session(&hub, &support, "n2"),
        );
        hub.ingest(&mut n1, &online("n1", 1)).unwrap();
        hub.ingest(&mut n1, &event("n1", 2, checkout("n1")))
            .unwrap();
        hub.ingest(&mut n2, &online("n2", 1)).unwrap();
        hub.ingest(&mut n2, &event("n2", 2, checkout("n2")))
            .unwrap();
        for (node, session, seq) in [("n1", &mut n1, 3), ("n2", &mut n2, 3)] {
            let mut started = Event::decode(agent(node, seq, "lead").as_slice()).unwrap();
            if let Some(Body::AgentStarted(a)) = &mut started.body {
                a.first_run_id = vec![1; 16];
                a.run_id = vec![2; 16];
            }
            hub.ingest(session, &started.encode_to_vec()).unwrap();
        }
        let list = v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: "task_list".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        let _ = hub.board_call("n2", &list, now);
        assert!(hub.boards.has("p"), "the hub's board of p");
        let set = |node: &str, target: &str| v::CommandRequest {
            target_node: target.into(),
            command: Some(v::command_request::Command::TeamRoleSet(v::TeamRoleSet {
                project_id: "p".into(),
                expected_team_version: 0,
                agent: Some(v::TeamAgentIdentity {
                    node_id: node.into(),
                    agent_id: "lead".into(),
                    first_run_id: vec![1; 16],
                }),
                expected_run_id: vec![2; 16],
                change: Some(v::team_role_set::Change::Role(v::TeamRole::Leader as i32)),
            })),
            ..Default::default()
        };
        let end = v::CommandRequest {
            command: Some(v::command_request::Command::TeamGrantSet(v::TeamGrantSet {
                project_id: "p".into(),
                expected_team_version: 0,
                change: Some(v::team_grant_set::Change::End(true)),
            })),
            ..Default::default()
        };
        // n2 still writes p's board as its own (Review off, its team only): the change goes to it, the CLI's (no target) too.
        hub.ingest(
            &mut n2,
            &event("n2", 4, local_board(v::LocalTaskBoardState::Writable, 1)),
        )
        .unwrap();
        assert!(hub
            .view()
            .0
            .local_boards
            .contains_key(&("n2".to_string(), "p".to_string())));
        assert!(hub
            .shared_team_command(&set("n2", ""), "owner", now)
            .is_none());
        assert!(hub
            .shared_team_command(&set("n2", "n2"), "owner", now)
            .is_none());
        assert!(
            hub.shared_team_command(&end, "owner", now).is_none(),
            "a grant's end names no machine"
        );
        // n1 writes no board of its own: the hub answers for its agent, as before.
        assert!(hub
            .shared_team_command(&set("n1", ""), "owner", now)
            .is_some());
        // Frozen while it is being handed over: still n2's.
        hub.ingest(
            &mut n2,
            &event("n2", 5, local_board(v::LocalTaskBoardState::Frozen, 2)),
        )
        .unwrap();
        assert!(hub
            .shared_team_command(&set("n2", ""), "owner", now)
            .is_none());
        // Handed to the hub: the hub writes the team.
        hub.ingest(
            &mut n2,
            &event("n2", 6, local_board(v::LocalTaskBoardState::Promoted, 3)),
        )
        .unwrap();
        assert!(hub
            .shared_team_command(&set("n2", "n2"), "owner", now)
            .is_some());
        assert!(hub.shared_team_command(&end, "owner", now).is_some());
    }

    #[test]
    fn shared_specialists_use_the_team_version_and_never_publish_the_brief() {
        use agora_protocol::v1::{self as v, specialist_request::Action};
        let hub = hub();
        let now = crate::server::now_ms() + crate::board::JOIN_WAIT_MS + 100;
        let ask = |expected, action| {
            hub.shared_specialists(
                &v::SpecialistRequest {
                    project_id: "p".into(),
                    expected_team_version: expected,
                    action: Some(action),
                },
                now,
            )
        };
        assert!(ask(0, Action::Read(true)).is_err());
        hub.boards
            .install_team_for_test("p", agora_core::team::TeamState::default());
        let create = Action::Create(v::SpecialistDefinition {
            name: "Design".into(),
            icon: "palette".into(),
            base: v::TeamRole::Developer as i32,
            instructions: "private brief".into(),
            role: None,
        });
        let data = ask(0, create.clone()).unwrap();
        assert_eq!(data.team_version, 1);
        assert!(ask(0, create).is_err());
        assert_eq!(data, ask(0, Action::Read(true)).unwrap());
        for event in hub.store().events_after(0, 1000).unwrap() {
            assert!(!String::from_utf8_lossy(&event.payload).contains("private brief"));
        }
    }

    /// ADR-0155 (t-2931 slices 3b, 3c): the hub writes the team of a project its shared board writes. The named agent must be the one
    /// its machine announced under that first run, in that project, and a bound run its live run; the change is stored with the board
    /// and stated by the hub (no writer), so the view and the snapshot hold it. When the bound run ends the hub unbinds it at the
    /// next version, once: a hub opened again on the same store states nothing more. A project the hub's board does not write is
    /// left to the agent's machine.
    #[test]
    fn the_hub_writes_a_shared_projects_team_and_unbinds_a_run_that_ended() {
        use agora_protocol::v1 as v;
        let dir = std::env::temp_dir().join(format!("hub-shared-team-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let support = support();
        let now = crate::server::now_ms() + crate::board::JOIN_WAIT_MS + 100;
        let event = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let checkout = |node: &str| {
            Body::CheckoutDiscovered(v::CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            })
        };
        let team_changes = |hub: &Hub| {
            hub.store()
                .events_after(0, 1000)
                .unwrap()
                .iter()
                .filter(|row| {
                    matches!(
                        Event::decode(row.payload.as_slice()).unwrap().body,
                        Some(Body::TeamChanged(_))
                    )
                })
                .count()
        };
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let (mut n1, mut n2) = (
                open_session(&hub, &support, "n1"),
                open_session(&hub, &support, "n2"),
            );
            hub.ingest(&mut n1, &online("n1", 1)).unwrap();
            hub.ingest(&mut n1, &event("n1", 2, checkout("n1")))
                .unwrap();
            hub.ingest(&mut n2, &online("n2", 1)).unwrap();
            hub.ingest(&mut n2, &event("n2", 2, checkout("n2")))
                .unwrap();
            let mut started = Event::decode(agent("n2", 3, "lead").as_slice()).unwrap();
            if let Some(Body::AgentStarted(a)) = &mut started.body {
                a.first_run_id = vec![1; 16];
                a.run_id = vec![2; 16];
            }
            hub.ingest(&mut n2, &started.encode_to_vec()).unwrap();
            let list = v::BoardCall {
                from_agent: "lead".into(),
                project_id: "p".into(),
                tool: "task_list".into(),
                arguments_json: "{}".into(),
                ..Default::default()
            };
            let _ = hub.board_call("n2", &list, now);
            assert!(hub.boards.has("p"), "the shared board");
            let who = |first: u8| v::TeamAgentIdentity {
                node_id: "n2".into(),
                agent_id: "lead".into(),
                first_run_id: vec![first; 16],
            };
            let set = |project: &str, first: u8, run: u8| v::CommandRequest {
                command: Some(v::command_request::Command::TeamRoleSet(v::TeamRoleSet {
                    project_id: project.into(),
                    expected_team_version: 0,
                    agent: Some(who(first)),
                    expected_run_id: vec![run; 16],
                    change: Some(v::team_role_set::Change::Role(v::TeamRole::Leader as i32)),
                })),
                ..Default::default()
            };
            let field = |r: Option<Result<v::ProjectTeam, agora_protocol::Error>>| {
                let e = r.expect("the hub answers").expect_err("refused");
                match e.params.get("field") {
                    Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
                    _ => panic!("{e:?}"),
                }
            };
            assert!(
                hub.shared_team_command(&set("q", 1, 2), "owner", now)
                    .is_none(),
                "not the hub's board"
            );
            assert_eq!(
                field(hub.shared_team_command(&set("p", 9, 2), "owner", now)),
                "first_run_id"
            );
            assert_eq!(
                field(hub.shared_team_command(&set("p", 1, 3), "owner", now)),
                "expected_run_id"
            );
            let mut stranger = set("p", 1, 2);
            if let Some(v::command_request::Command::TeamRoleSet(c)) = &mut stranger.command {
                c.agent.as_mut().unwrap().node_id = "n1".into();
            }
            assert_eq!(
                field(hub.shared_team_command(&stranger, "owner", now)),
                "agent"
            );
            assert_eq!(team_changes(&hub), 0, "a refusal states nothing");
            let team = hub
                .shared_team_command(&set("p", 1, 2), "owner", now)
                .unwrap()
                .unwrap();
            assert_eq!(
                (team.team_version, team.local_board_node_id.as_str()),
                (1, "")
            );
            assert_eq!(team.members[0].bound_run_id, vec![2; 16]);
            let (view, pos) = hub.view();
            let held = view
                .teams
                .get(&(String::new(), "p".to_string()))
                .expect("the hub's copy");
            assert_eq!(held.version, 1);
            let snapshot = crate::server::snapshot_of(&view, pos);
            assert_eq!(snapshot.team.len(), 1);
            let lead = snapshot
                .agents
                .iter()
                .find(|a| a.agent_id == "n2/lead")
                .unwrap();
            assert_eq!(lead.team_role(), v::TeamRole::Leader);
            let read = |first: u8, run: u8| {
                let call = v::BoardCall {
                    tool: agora_mesh::mcp::SPECIALIST_READ.into(),
                    arguments_json: serde_json::json!({
                        "first_run": vec![first; 16], "run": vec![run; 16], "language": "en"
                    })
                    .to_string(),
                    ..list.clone()
                };
                hub.board_call("n2", &call, now)
            };
            assert_eq!(
                board_result(read(1, 2)).get("specialist"),
                Some(&serde_json::Value::Null)
            );
            for stale in [read(1, 3), read(3, 2)] {
                assert!(matches!(stale.verdict, crate::board::Verdict::Invalid(_)));
            }
            // The machine starts again keeping the agent (its `NodeOnline` names the run, its `AgentStarted` takes it up): the binding
            // stays.
            let mut kept = Event::decode(online("n2", 4).as_slice()).unwrap();
            if let Some(Body::NodeOnline(o)) = &mut kept.body {
                o.retained_agent_runs = vec![v::RetainedAgentRun {
                    agent_id: "lead".into(),
                    run_id: vec![2; 16],
                }];
            }
            hub.ingest(&mut n2, &kept.encode_to_vec()).unwrap();
            assert_eq!(
                hub.boards.team("p").version(),
                1,
                "a kept run is not unbound"
            );
            let mut taken_up = started.clone();
            taken_up.seq = 5;
            if let Some(Body::AgentStarted(a)) = &mut taken_up.body {
                a.same_process = true;
            }
            hub.ingest(&mut n2, &taken_up.encode_to_vec()).unwrap();
            assert_eq!(hub.boards.team("p").version(), 1);
            // It starts again without the agent: the run ended, the role stays, unbound, at the next version.
            hub.ingest(&mut n2, &online("n2", 6)).unwrap();
            let held = hub.boards.team("p");
            assert_eq!(held.version(), 2);
            assert!(held
                .members()
                .all(|(_, m)| m.binding.is_none() && m.role == agora_core::team::Role::Leader));
            assert_eq!(
                hub.view().0.teams[&(String::new(), "p".to_string())].version,
                2
            );
            assert_eq!(team_changes(&hub), 2);
        }
        // Opened again on the same store: the statements in the log carry the team, and nothing new is stated.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert_eq!(
            hub.view().0.teams[&(String::new(), "p".to_string())].version,
            2
        );
        assert_eq!(team_changes(&hub), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0155 slice 2 (t-2128 S7a): the hub takes the owner's grant for a project its shared board writes. Only at the exact next
    /// version, in shape, signed by a device the session's person registered on this hub (another person's or no signature is refused
    /// without naming a device), naming the leader as its machine announced it bound to its live run. It is stored with the board and
    /// stated (the owner's copy and snapshot hold it), comes back when the hub opens the store again, and the hub ends it by itself at
    /// its expiry with `grant_ended`, once. An end with no grant in force is refused; a project the hub's board does not write is left to
    /// its machine.
    #[test]
    fn the_hub_takes_a_shared_projects_grant_signed_by_an_owner_device_and_ends_it_at_its_expiry() {
        use agora_protocol::v1 as v;
        use agora_protocol::ErrorCode;
        let dir = std::env::temp_dir().join(format!("hub-shared-grant-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let event = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let statements = |hub: &Hub| -> Vec<v::TeamChanged> {
            hub.store()
                .events_after(0, 1000)
                .unwrap()
                .iter()
                .filter_map(
                    |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                        Some(Body::TeamChanged(c)) => Some(c),
                        _ => None,
                    },
                )
                .collect()
        };
        let key = crate::devices::tests::Key::new();
        let lead = v::TeamAgentIdentity {
            node_id: "n2".into(),
            agent_id: "lead".into(),
            first_run_id: vec![1; 16],
        };
        let signed = |version: u64, bound: u8, issued: u64, expires: u64| {
            let mut g = v::TeamGrant {
                project_id: "p".into(),
                leader: Some(lead.clone()),
                bound_run_id: vec![bound; 16],
                team_version: version,
                actions: vec!["create".into(), "give".into()],
                include_skip_permissions: false,
                issued_at_ms: issued,
                expires_at_ms: expires,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: "d1".into(),
                signature: Vec::new(),
            };
            g.signature = key.sign(&agora_protocol::team_grant::message_of(&g));
            g
        };
        let grant_set = |project: &str, expected: u64, change| v::CommandRequest {
            command: Some(v::command_request::Command::TeamGrantSet(v::TeamGrantSet {
                project_id: project.into(),
                expected_team_version: expected,
                change: Some(change),
            })),
            ..Default::default()
        };
        let give = |g: v::TeamGrant| v::team_grant_set::Change::Grant(g);
        let refused = |r: Option<Result<v::ProjectTeam, agora_protocol::Error>>| {
            let e = r.expect("the hub answers").expect_err("refused");
            let field = match e.params.get("field") {
                Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
                _ => String::new(),
            };
            (e.code, field)
        };
        let expires = real + agora_protocol::team_grant::DEFAULT_GRANT_MS;
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            crate::devices::Devices::new(hub.store())
                .register("owner", &key.register("d1", "phone", real), real)
                .unwrap();
            let (mut n1, mut n2) = (
                open_session(&hub, &support, "n1"),
                open_session(&hub, &support, "n2"),
            );
            hub.ingest(&mut n1, &online("n1", 1)).unwrap();
            hub.ingest(
                &mut n1,
                &event(
                    "n1",
                    2,
                    Body::CheckoutDiscovered(v::CheckoutDiscovered {
                        checkout_id: "c".into(),
                        node_id: "n1".into(),
                        project_id: "p".into(),
                        path: "/project".into(),
                    }),
                ),
            )
            .unwrap();
            hub.ingest(&mut n2, &online("n2", 1)).unwrap();
            hub.ingest(
                &mut n2,
                &event(
                    "n2",
                    2,
                    Body::CheckoutDiscovered(v::CheckoutDiscovered {
                        checkout_id: "c".into(),
                        node_id: "n2".into(),
                        project_id: "p".into(),
                        path: "/project".into(),
                    }),
                ),
            )
            .unwrap();
            let mut started = Event::decode(agent("n2", 3, "lead").as_slice()).unwrap();
            if let Some(Body::AgentStarted(a)) = &mut started.body {
                a.first_run_id = vec![1; 16];
                a.run_id = vec![2; 16];
            }
            hub.ingest(&mut n2, &started.encode_to_vec()).unwrap();
            let list = v::BoardCall {
                from_agent: "lead".into(),
                project_id: "p".into(),
                tool: "task_list".into(),
                arguments_json: "{}".into(),
                ..Default::default()
            };
            let _ = hub.board_call("n2", &list, now);
            assert!(hub.boards.has("p"), "the shared board");
            let role = v::CommandRequest {
                command: Some(v::command_request::Command::TeamRoleSet(v::TeamRoleSet {
                    project_id: "p".into(),
                    expected_team_version: 0,
                    agent: Some(lead.clone()),
                    expected_run_id: vec![2; 16],
                    change: Some(v::team_role_set::Change::Role(v::TeamRole::Leader as i32)),
                })),
                ..Default::default()
            };
            hub.shared_team_command(&role, "owner", now)
                .unwrap()
                .unwrap();
            let end = v::team_grant_set::Change::End(true);
            assert_eq!(
                refused(hub.shared_team_command(&grant_set("p", 1, end), "owner", now)),
                (ErrorCode::ProtocolInvalidMessage, "change".into()),
                "no grant in force"
            );
            let good = signed(2, 2, real, expires);
            assert!(
                hub.shared_team_command(&grant_set("q", 1, give(good.clone())), "owner", now)
                    .is_none(),
                "not the hub's board"
            );
            let bad_signature = ErrorCode::ApprovalSignatureInvalid;
            let mut forged = good.clone();
            forged.include_skip_permissions = true;
            for (request, user, expected) in [
                (
                    grant_set("p", 1, give(forged)),
                    "owner",
                    (bad_signature.clone(), String::new()),
                ),
                (
                    grant_set("p", 1, give(good.clone())),
                    "member-1",
                    (bad_signature.clone(), String::new()),
                ),
                (
                    grant_set("p", 2, give(good.clone())),
                    "owner",
                    (ErrorCode::ProtocolInvalidMessage, "grant".into()),
                ),
                (
                    grant_set("p", 1, give(signed(2, 3, real, expires))),
                    "owner",
                    (ErrorCode::ProtocolInvalidMessage, "grant".into()),
                ),
                (
                    grant_set("p", 1, give(signed(2, 2, real - 60_000, real - 1))),
                    "owner",
                    (ErrorCode::TeamGrantExpired, String::new()),
                ),
            ] {
                assert_eq!(
                    refused(hub.shared_team_command(&request, user, now)),
                    expected
                );
            }
            assert_eq!(statements(&hub).len(), 1, "a refusal states nothing");
            let team = hub
                .shared_team_command(&grant_set("p", 1, give(good.clone())), "owner", now)
                .unwrap()
                .unwrap();
            assert_eq!((team.team_version, team.grant.as_deref()), (2, Some(&good)));
            let said = statements(&hub);
            assert_eq!(
                (
                    said[1].team_version,
                    said[1].grant.as_deref(),
                    said[1].grant_ended
                ),
                (2, Some(&good), false)
            );
            // t-3205 S11b (agora-ac's Q3): the statement that set the grant names the person whose device signed it, and the board keeps
            // them with that grant; the role change before it names nobody.
            assert_eq!(
                (
                    said[0].actor_person_id.as_str(),
                    said[1].actor_person_id.as_str()
                ),
                ("", "owner")
            );
            assert_eq!(hub.boards.granted_by("p"), Some((2, "owner".into())));
            let (view, pos) = hub.view();
            let snapshot = crate::server::snapshot_of(&view, pos);
            assert_eq!(snapshot.team[0].grant.as_deref(), Some(&good));
        }
        // Opened again on the same store: the grant comes back with the board, and the hub ends it at its expiry, once.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let list = v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: "task_list".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        let _ = hub.board_call("n2", &list, now);
        assert_eq!(
            hub.boards.team("p").grant().map(|g| g.version),
            Some(2),
            "restored with the board"
        );
        assert_eq!(
            hub.boards.granted_by("p"),
            Some((2, "owner".into())),
            "who granted it, restored with it"
        );
        hub.end_expired_grants(expires - 1);
        assert_eq!(statements(&hub).len(), 2, "not yet");
        // t-3669 (agora-ac's N1 on S7a): while the store refuses the end, the board is put back and the hub says so once, not at
        // every 5 s sweep; a stored end ends the run of refusals.
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        for at in expires..expires + 3 {
            hub.end_expired_grants(at);
        }
        assert_eq!(
            hub.boards.team("p").grant().map(|g| g.version),
            Some(2),
            "put back while not stored"
        );
        assert_eq!(hub.lock().grant_end_logs, 1, "said once");
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        hub.end_expired_grants(expires);
        let team = hub.boards.team("p");
        assert_eq!((team.version(), team.grant()), (3, None));
        let said = statements(&hub);
        assert_eq!(
            (
                said[2].team_version,
                said[2].grant.is_none(),
                said[2].grant_ended
            ),
            (3, true, true)
        );
        assert_eq!(hub.boards.granted_by("p"), None, "no grant, nobody");
        hub.end_expired_grants(expires + 1);
        assert_eq!(statements(&hub).len(), 3, "once");
        assert!(hub.view().0.teams[&(String::new(), "p".to_string())]
            .grant
            .is_none());
        // What the hub said is keyed on the grant, not the project: a grant given over one whose end was never stored (the owner's
        // command stores it, not the sweep) is said again when the store refuses its end too.
        let refuse = || {
            other
                .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;")
                .unwrap()
        };
        let take = || other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let later = expires + agora_protocol::team_grant::DEFAULT_GRANT_MS;
        hub.shared_team_command(
            &grant_set("p", 3, give(signed(4, 2, expires, later))),
            "owner",
            expires + 2,
        )
        .unwrap()
        .unwrap();
        refuse();
        for at in later..later + 3 {
            hub.end_expired_grants(at);
        }
        assert_eq!(hub.lock().grant_end_logs, 2, "said once, for grant 4");
        take();
        let last = later + agora_protocol::team_grant::DEFAULT_GRANT_MS;
        hub.shared_team_command(
            &grant_set("p", 4, give(signed(5, 2, later, last))),
            "owner",
            later + 3,
        )
        .unwrap()
        .unwrap();
        refuse();
        for at in last..last + 3 {
            hub.end_expired_grants(at);
        }
        assert_eq!(
            hub.boards.team("p").grant().map(|g| g.version),
            Some(5),
            "put back while not stored"
        );
        assert_eq!(hub.lock().grant_end_logs, 3, "said once more, for grant 5");
        take();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0169 Amendment A (t-6269 S3d-1a): the hub takes the owner's flow for a shared project as a node's board takes one for its own:
    /// the next team version, the flow read and runnable (Review as the project has it), every slot bound, a bound agent a member of the
    /// team, and the signature of a device the owner registered here. It sets the flow on the team at that version, records it, replaces
    /// it with another, stops it, and keeps it (stopped) with the board across a restart. A project its board does not write is not its.
    #[test]
    fn the_hub_enables_replaces_and_stops_a_shared_projects_flow_signed_by_an_owner_device() {
        use agora_protocol::v1 as v;
        use agora_protocol::ErrorCode;
        let dir = std::env::temp_dir().join(format!("hub-shared-flow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let event = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let flows = |hub: &Hub| -> Vec<v::FlowChanged> {
            hub.store()
                .events_after(0, 1000)
                .unwrap()
                .iter()
                .filter_map(
                    |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                        Some(Body::FlowChanged(c)) => Some(c),
                        _ => None,
                    },
                )
                .collect()
        };
        let toml = |name: &str, review: bool| {
            let ask = if review {
                "\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"tell-leader\"\n"
            } else {
                ""
            };
            let after_wait = if review { "review" } else { "tell-leader" };
            format!(
                "format = 1\nname = \"{name}\"\nslots = [\"developer\"]\n\n\
                 [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give-developer\"\n\n\
                 [[steps]]\nid = \"give-developer\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"wait-developer\"\n\n\
                 [[steps]]\nid = \"wait-developer\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"{after_wait}\"\n\n\
                 [[steps]]\nid = \"tell-leader\"\nkind = \"message\"\nto = \"leader\"\ntext = \"Done.\"\nnext = \"take\"\n{ask}"
            )
            .into_bytes()
        };
        let key = crate::devices::tests::Key::new();
        let lead = v::TeamAgentIdentity {
            node_id: "n2".into(),
            agent_id: "lead".into(),
            first_run_id: vec![1; 16],
        };
        let developer = |to| v::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(to),
        };
        let as_role = v::flow_role_binding::To::Role(v::TeamRole::Developer as i32);
        let signed = |name: &str, review: bool, version: u64, device: &str, to| {
            let flow = toml(name, review);
            let mut s = v::FlowStatement {
                project_id: "p".into(),
                name: name.into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow,
                bindings: vec![developer(to)],
                budget: None,
                include_skip_permissions: false,
                team_version: version,
                issued_at_ms: real,
                expires_at_ms: real + 60 * 60 * 1000,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: device.into(),
                signature: Vec::new(),
                replaces_flow_sha256: Vec::new(),
            };
            s.signature = key.sign(&agora_protocol::flow::message_of(&s));
            s
        };
        let enable = |s: v::FlowStatement, expected: u64| v::CommandRequest {
            command: Some(v::command_request::Command::FlowEnable(v::FlowEnable {
                statement: Some(s),
                expected_team_version: expected,
            })),
            ..Default::default()
        };
        let stop = |project: &str, sha: &[u8], task: &str| v::CommandRequest {
            command: Some(v::command_request::Command::FlowStop(v::FlowStop {
                project_id: project.into(),
                flow_sha256: sha.to_vec(),
                task_id: task.into(),
            })),
            ..Default::default()
        };
        let refused = |r: Option<Result<v::FlowInfo, agora_protocol::Error>>| {
            let e = r.expect("the hub answers").expect_err("refused");
            let field = match e.params.get("field") {
                Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
                _ => String::new(),
            };
            (e.code, field)
        };
        let list = v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: "task_list".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        // The flow with a Review step reads well: the hub refuses it only for the project's Review being off.
        assert!(agora_core::flow::parse(&toml("lead-dev", true)).is_ok());
        let first = signed("lead-dev", false, 1, "d1", as_role.clone());
        let second = signed("lead-dev-two", false, 2, "d1", as_role.clone());
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            crate::devices::Devices::new(hub.store())
                .register("owner", &key.register("d1", "phone", real), real)
                .unwrap();
            let (mut n1, mut n2) = (
                open_session(&hub, &support, "n1"),
                open_session(&hub, &support, "n2"),
            );
            for (session, node) in [(&mut n1, "n1"), (&mut n2, "n2")] {
                hub.ingest(session, &online(node, 1)).unwrap();
                let checkout = Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                });
                hub.ingest(session, &event(node, 2, checkout)).unwrap();
            }
            let mut started = Event::decode(agent("n2", 3, "lead").as_slice()).unwrap();
            if let Some(Body::AgentStarted(a)) = &mut started.body {
                a.first_run_id = vec![1; 16];
                a.run_id = vec![2; 16];
            }
            hub.ingest(&mut n2, &started.encode_to_vec()).unwrap();
            assert!(
                hub.shared_flow_command(&enable(first.clone(), 0), "owner", now)
                    .is_none(),
                "no board for the project yet: not the hub's"
            );
            let _ = hub.board_call("n2", &list, now);
            assert!(hub.boards.has("p"), "the shared board");
            let mut forged = first.clone();
            forged.include_skip_permissions = true;
            let mut elsewhere = first.clone();
            elsewhere.project_id = "q".into();
            let mut spelled = first.clone();
            spelled.project_id = "P".into();
            let bad_signature = (ErrorCode::ApprovalSignatureInvalid, String::new());
            let invalid = |field: &str| (ErrorCode::ProtocolInvalidMessage, field.to_string());
            for (request, user, expected) in [
                (enable(forged, 0), "owner", bad_signature.clone()),
                (enable(first.clone(), 0), "member-1", bad_signature.clone()),
                (
                    enable(signed("lead-dev", false, 1, "d2", as_role.clone()), 0),
                    "owner",
                    bad_signature.clone(),
                ),
                (enable(first.clone(), 1), "owner", invalid("statement")),
                (
                    enable(signed("lead-dev", false, 2, "d1", as_role.clone()), 1),
                    "owner",
                    invalid("team_version"),
                ),
                (
                    enable(signed("lead-dev", true, 1, "d1", as_role.clone()), 0),
                    "owner",
                    invalid("flow"),
                ),
                (
                    enable(
                        signed(
                            "lead-dev",
                            false,
                            1,
                            "d1",
                            v::flow_role_binding::To::Agent(lead.clone()),
                        ),
                        0,
                    ),
                    "owner",
                    invalid("flow"),
                ),
            ] {
                assert_eq!(
                    refused(hub.shared_flow_command(&request, user, now)),
                    expected
                );
            }
            // S3d-1b: a client's flow naming a machine is refused for this project (only the hub relays it), not for another.
            assert!(hub.names_a_shared_flow(&enable(first.clone(), 0)));
            assert!(hub.names_a_shared_flow(&stop("p", &first.flow_sha256, "")));
            assert!(!hub.names_a_shared_flow(&enable(elsewhere.clone(), 0)));
            for other in [elsewhere, spelled] {
                assert!(
                    hub.shared_flow_command(&enable(other, 0), "owner", now)
                        .is_none(),
                    "not the hub's board (an id that is not a remote's path is not folded)"
                );
            }
            assert!(flows(&hub).is_empty(), "a refusal records nothing");
            let info = hub
                .shared_flow_command(&enable(first.clone(), 0), "owner", now)
                .unwrap()
                .unwrap();
            assert_eq!(
                (info.team_version, info.state, info.name.as_str()),
                (1, v::FlowState::Enabled as i32, "lead-dev")
            );
            assert_eq!(hub.boards.team("p").version(), 1, "the flow made version 1");
            let said = flows(&hub);
            assert_eq!(said.len(), 1);
            assert_eq!(
                (
                    said[0].state,
                    said[0].actor_person_id.as_str(),
                    said[0].actor_device_id.as_str(),
                    said[0].statement.as_ref()
                ),
                (v::FlowState::Enabled as i32, "owner", "d1", Some(&first))
            );
            let (view, pos) = hub.view();
            let snapshot = crate::server::snapshot_of(&view, pos);
            assert_eq!(snapshot.flows.len(), 1, "the window sees the flow in force");
            assert_eq!(snapshot.flows[0].local_board_node_id, "", "the hub's board");
            // Another flow in its place: the first is replaced, at the next version.
            hub.shared_flow_command(&enable(second.clone(), 1), "owner", now)
                .unwrap()
                .unwrap();
            let said = flows(&hub);
            assert_eq!(
                said[1..]
                    .iter()
                    .map(|c| (c.state, c.flow_sha256.clone()))
                    .collect::<Vec<_>>(),
                [
                    (v::FlowState::Replaced as i32, first.flow_sha256.clone()),
                    (v::FlowState::Enabled as i32, second.flow_sha256.clone()),
                ]
            );
            let not_enabled = (ErrorCode::FlowNotEnabled, String::new());
            for request in [
                stop("p", &first.flow_sha256, ""),
                stop("p", &second.flow_sha256, "t-1"),
            ] {
                assert_eq!(
                    refused(hub.shared_flow_command(&request, "owner", now)),
                    not_enabled
                );
            }
            assert_eq!(
                refused(hub.shared_flow_command(&stop("p", &[1; 31], ""), "owner", now)),
                invalid("flow_sha256")
            );
            let stopped = hub
                .shared_flow_command(&stop("p", &second.flow_sha256, ""), "owner", now)
                .unwrap()
                .unwrap();
            assert_eq!(stopped.state, v::FlowState::Stopped as i32);
            assert_eq!(
                refused(hub.shared_flow_command(&stop("p", &second.flow_sha256, ""), "owner", now)),
                not_enabled,
                "stopped already"
            );
            let last = flows(&hub).pop().unwrap();
            assert_eq!(
                (
                    last.state,
                    last.statement.is_none(),
                    last.actor_person_id.as_str()
                ),
                (v::FlowState::Stopped as i32, true, "owner")
            );
            let (view, pos) = hub.view();
            assert!(crate::server::snapshot_of(&view, pos).flows.is_empty());
        }
        // Opened again on the same store: the flow comes back with the board's team, stopped.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _ = hub.board_call("n2", &list, now);
        let (kept, flow) = hub.boards.flow("p").expect("restored with the board");
        assert_eq!(
            (
                kept.sha256.as_slice(),
                kept.version,
                flow.run.state,
                flow.by.as_str()
            ),
            (
                second.flow_sha256.as_slice(),
                2,
                v::FlowState::Stopped,
                "owner"
            )
        );
        assert_eq!(hub.boards.team("p").version(), 2);
        // The same flow enabled again at the next version runs; Stop takes it again.
        let again = signed("lead-dev-two", false, 3, "d1", as_role);
        hub.shared_flow_command(&enable(again.clone(), 2), "owner", now)
            .unwrap()
            .unwrap();
        assert_eq!(
            hub.boards.flow("p").map(|(k, f)| (k.version, f.run.state)),
            Some((3, v::FlowState::Enabled))
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0185 step 03 (t-8400): the hub takes a pinned flow for a shared project as an ordinary one, with the signature in the specialist
    /// domain and the pins checked against the team before anything changes. Every refusal leaves the team, the flow and the log as they
    /// were; the accepted record is the complete enable, passes the common pin rule, comes back after a restart, and the wire still says
    /// the capability is missing.
    #[test]
    fn the_hub_installs_a_pinned_flow_only_whole_and_only_with_a_specialist_domain_signature() {
        use agora_core::team::specialists::{Assignment, Change, Revision};
        use agora_core::team::{AgentIdentity, Role, TeamChange};
        use agora_protocol::v1 as v;
        use agora_protocol::ErrorCode;
        let dir = std::env::temp_dir().join(format!("hub-pinned-flow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let key = crate::devices::tests::Key::new();
        let lead = v::TeamAgentIdentity {
            node_id: "n2".into(),
            agent_id: "lead".into(),
            first_run_id: vec![1; 16],
        };
        let ghost = v::TeamAgentIdentity {
            agent_id: "ghost".into(),
            ..lead.clone()
        };
        let flow_named = |name: &str| {
            format!("format = 1\nname = \"{name}\"\nslots = [\"developer\"]\n\n\
             [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give-developer\"\n\n\
             [[steps]]\nid = \"give-developer\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"wait-developer\"\n\n\
             [[steps]]\nid = \"wait-developer\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tell-leader\"\n\n\
             [[steps]]\nid = \"tell-leader\"\nkind = \"message\"\nto = \"leader\"\ntext = \"Done.\"\nnext = \"take\"\n")
        .into_bytes()
        };
        let ux = Revision { id: 2, revision: 2 };
        let pin = |agent_run: u8, role: Revision| v::SpecialistFlowBinding {
            slot: "developer".into(),
            role: Some(v::SpecialistRevision {
                id: role.id,
                revision: role.revision,
            }),
            run_id: vec![agent_run; 16],
        };
        // `domain`: true signs the specialist message, false the ordinary one (a stripped-pins signature).
        let pinned_with = |name: &str,
                           nonce: &str,
                           to: v::TeamAgentIdentity,
                           pins: Vec<v::SpecialistFlowBinding>,
                           expected: u64,
                           device: &str,
                           domain: bool| {
            let flow = flow_named(name);
            let mut s = v::FlowStatement {
                project_id: "p".into(),
                name: name.into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow,
                bindings: vec![v::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(v::flow_role_binding::To::Agent(to)),
                }],
                budget: None,
                include_skip_permissions: false,
                team_version: expected + 1,
                issued_at_ms: real,
                expires_at_ms: real + 60 * 60 * 1000,
                nonce: nonce.into(),
                signer_device_id: device.into(),
                signature: vec![0; 64],
                replaces_flow_sha256: Vec::new(),
            };
            let mut e = v::SpecialistFlowEnable {
                statement: Some(s.clone()),
                pins,
                expected_team_version: expected,
            };
            s.signature = key.sign(&if domain {
                agora_protocol::flow::specialist_message(&e, now).unwrap()
            } else {
                agora_protocol::flow::message_of(&s)
            });
            e.statement = Some(s);
            e
        };
        let pinned = |to: v::TeamAgentIdentity,
                      pins: Vec<v::SpecialistFlowBinding>,
                      expected: u64,
                      device: &str,
                      domain: bool| {
            pinned_with(
                "lead-dev",
                "0123456789abcdef0123456789abcdef",
                to,
                pins,
                expected,
                device,
                domain,
            )
        };
        let request = |e: &v::SpecialistFlowEnable| v::CommandRequest {
            command: Some(v::command_request::Command::SpecialistFlowEnable(e.clone())),
            ..Default::default()
        };
        let events_of = |hub: &Hub| hub.store().events_after(0, 100_000).unwrap().len();
        let pinned_changes = |hub: &Hub| -> Vec<v::FlowChanged> {
            hub.store()
                .events_after(0, 100_000)
                .unwrap()
                .iter()
                .filter_map(
                    |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                        Some(Body::FlowChanged(c)) => Some(c),
                        _ => None,
                    },
                )
                .collect()
        };
        let final_record: Vec<u8>;
        let list = v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: "task_list".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            crate::devices::Devices::new(hub.store())
                .register("owner", &key.register("d1", "phone", real), real)
                .unwrap();
            let (mut n1, mut n2) = (
                open_session(&hub, &support, "n1"),
                open_session(&hub, &support, "n2"),
            );
            for (session, node) in [(&mut n1, "n1"), (&mut n2, "n2")] {
                hub.ingest(session, &online(node, 1)).unwrap();
                let checkout = Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                });
                hub.ingest(
                    session,
                    &Event {
                        producer_id: node.into(),
                        seq: 2,
                        at_ms: 2,
                        body: Some(checkout),
                    }
                    .encode_to_vec(),
                )
                .unwrap();
            }
            let mut started = Event::decode(agent("n2", 3, "lead").as_slice()).unwrap();
            if let Some(Body::AgentStarted(a)) = &mut started.body {
                a.first_run_id = vec![1; 16];
                a.run_id = vec![2; 16];
            }
            hub.ingest(&mut n2, &started.encode_to_vec()).unwrap();
            let _ = hub.board_call("n2", &list, now);
            assert!(hub.boards.has("p"), "the shared board");
            // The team: lead is a bound developer who holds the UX specialist (version 3).
            let who = AgentIdentity {
                node: agora_core::NodeId::new("n2"),
                agent: agora_core::AgentId::new("lead"),
                first_run: agora_core::RunId::new([1; 16]),
            };
            let run = agora_core::RunId::new([2; 16]);
            hub.boards
                .change_team("p", |t| {
                    t.apply(
                        0,
                        &TeamChange::SetRole {
                            identity: who.clone(),
                            role: Some(Role::Developer),
                            run: Some(run),
                        },
                    )
                })
                .unwrap();
            hub.boards
                .change_team("p", |t| {
                    t.apply_specialist(
                        1,
                        agora_mesh::specialists::change(
                            agora_protocol::v1::specialist_request::Action::Create(
                                v::SpecialistDefinition {
                                    name: "UX".into(),
                                    icon: "palette".into(),
                                    instructions: "Check focus".into(),
                                    base: v::TeamRole::Developer as i32,
                                    role: None,
                                },
                            ),
                        )
                        .unwrap(),
                    )
                })
                .unwrap();
            hub.boards
                .change_team("p", |t| {
                    t.apply_specialist(2, Change::Assign(who.clone(), Assignment { role: ux, run }))
                })
                .unwrap();
            assert_eq!(hub.boards.team("p").version(), 3);
            let untouched = |hub: &Hub, events: usize| {
                assert_eq!(hub.boards.team("p").version(), 3, "the team");
                assert!(hub.boards.flow("p").is_none(), "no flow");
                assert_eq!(events_of(hub), events, "nothing stored");
            };
            let events = events_of(&hub);
            let good = pinned(lead.clone(), vec![pin(2, ux)], 3, "d1", true);
            let code = |hub: &Hub, e: &v::SpecialistFlowEnable, user: &str| {
                let mut g = hub.lock();
                let r = hub.shared_specialist_enable(&mut g, "p", e, user, now);
                drop(g);
                let err = r.expect_err("refused");
                let field = match err.params.get("field") {
                    Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
                    _ => String::new(),
                };
                (err.code, field)
            };
            let bad_signature = (ErrorCode::ApprovalSignatureInvalid, String::new());
            let invalid = |f: &str| (ErrorCode::ProtocolInvalidMessage, f.to_string());
            // The signature: the ordinary domain, a device that is not the owner's, a person who is not the owner.
            let stripped = pinned(lead.clone(), vec![pin(2, ux)], 3, "d1", false);
            assert_eq!(code(&hub, &stripped, "owner"), bad_signature);
            let other_device = pinned(lead.clone(), vec![pin(2, ux)], 3, "d2", true);
            assert_eq!(code(&hub, &other_device, "owner"), bad_signature);
            assert_eq!(code(&hub, &good, "member-1"), bad_signature);
            untouched(&hub, events);
            // Pins that the team does not hold: another run, another revision, a member the team does not have.
            let wrong_run = pinned(lead.clone(), vec![pin(9, ux)], 3, "d1", true);
            assert_eq!(code(&hub, &wrong_run, "owner"), invalid("pins"));
            let wrong_role = pinned(
                lead.clone(),
                vec![pin(2, Revision { id: 3, revision: 3 })],
                3,
                "d1",
                true,
            );
            assert_eq!(code(&hub, &wrong_role, "owner"), invalid("pins"));
            let not_a_member = pinned(ghost.clone(), vec![pin(2, ux)], 3, "d1", true);
            assert_eq!(code(&hub, &not_a_member, "owner"), invalid("flow"));
            // A stale team: the owner signed against version 2, the team is at 3.
            let stale = pinned(lead.clone(), vec![pin(2, ux)], 2, "d1", true);
            assert_eq!(code(&hub, &stale, "owner"), invalid("team_version"));
            // No pins is not a pinned flow.
            let bare = pinned(lead.clone(), Vec::new(), 3, "d1", false);
            assert_eq!(code(&hub, &bare, "owner"), invalid("flow"));
            untouched(&hub, events);
            // The wire (ADR-0185 step 14, t-9230: the capability is advertised): a pinned enable reaches the same checks; a stale one is
            // refused by them, not by a missing capability, and nothing is stored.
            let wire = hub
                .shared_flow_command(&request(&stale), "owner", now)
                .unwrap()
                .expect_err("stale");
            assert_eq!(wire.code, ErrorCode::ProtocolInvalidMessage);
            assert!(
                matches!(wire.params.get("field"), Some(agora_protocol::ParamValue::Str(f)) if f == "team_version")
            );
            untouched(&hub, events);
            // Accepted: the complete enable is the kept record, and it passes the rule both writers share.
            let info = {
                let mut g = hub.lock();
                hub.shared_specialist_enable(&mut g, "p", &good, "owner", now)
                    .unwrap()
            };
            assert_eq!(
                (info.team_version, info.state, info.name.as_str()),
                (4, v::FlowState::Enabled as i32, "lead-dev")
            );
            let team = hub.boards.team("p");
            assert_eq!(
                team.flow().map(|f| f.statement.clone()),
                Some(agora_protocol::flow::specialist_record(&good)),
                "the complete signed enable is what the team keeps"
            );
            assert_eq!(
                agora_mesh::specialists::check_pins(&team, &good, |_, _| true),
                Ok(())
            );
            let said = pinned_changes(&hub);
            assert_eq!(said.len(), 1);
            assert_eq!(
                (
                    said[0].state,
                    said[0].specialist_pins.clone(),
                    said[0].statement.clone()
                ),
                (
                    v::FlowState::Enabled as i32,
                    good.pins.clone(),
                    good.statement.clone()
                )
            );
            let (view, pos) = hub.view();
            assert_eq!(crate::server::snapshot_of(&view, pos).flows.len(), 1);
            // Competing enables made against the same team version (version 3): the first took version 4, so the others are stale, even
            // the same flow with the same pins signed again, and none of them stores anything.
            let events = events_of(&hub);
            let same_again = pinned_with(
                "lead-dev",
                "fedcba9876543210fedcba9876543210",
                lead.clone(),
                vec![pin(2, ux)],
                3,
                "d1",
                true,
            );
            let other_flow = pinned_with(
                "lead-dev-b",
                "0123456789abcdef0123456789abcdef",
                lead.clone(),
                vec![pin(2, ux)],
                3,
                "d1",
                true,
            );
            for rival in [&same_again, &other_flow, &good] {
                assert_eq!(code(&hub, rival, "owner"), invalid("team_version"));
            }
            assert_eq!(events_of(&hub), events, "a stale competitor stores nothing");
            assert_eq!(hub.boards.team("p").version(), 4);
            assert_eq!(
                pinned_changes(&hub).len(),
                1,
                "exactly one enable committed"
            );
            // A store that fails while another flow replaces it: the old flow stays, in memory and after a reopen, and the same request
            // succeeds once the store answers.
            let second = pinned_with(
                "lead-dev-b",
                "0123456789abcdef0123456789abcdef",
                lead.clone(),
                vec![pin(2, ux)],
                4,
                "d1",
                true,
            );
            let blocker = rusqlite::Connection::open(&path).unwrap();
            blocker.execute_batch("BEGIN EXCLUSIVE;").unwrap();
            assert_eq!(code(&hub, &second, "owner").0, ErrorCode::Internal);
            blocker.execute_batch("ROLLBACK;").unwrap();
            drop(blocker);
            assert_eq!(hub.boards.team("p").version(), 4, "the team is put back");
            assert_eq!(
                hub.boards.team("p").flow().map(|f| f.statement.clone()),
                Some(agora_protocol::flow::specialist_record(&good)),
                "the first flow is still the one in force"
            );
            assert_eq!(events_of(&hub), events, "nothing stored by the failed one");
            let again = {
                let mut g = hub.lock();
                hub.shared_specialist_enable(&mut g, "p", &second, "owner", now)
                    .unwrap()
            };
            assert_eq!((again.team_version, again.name.as_str()), (5, "lead-dev-b"));
            assert_eq!(
                hub.boards.team("p").flow().map(|f| f.statement.clone()),
                Some(agora_protocol::flow::specialist_record(&second))
            );
            assert_eq!(
                pinned_changes(&hub)
                    .iter()
                    .map(|c| c.state)
                    .collect::<Vec<_>>(),
                [
                    v::FlowState::Enabled as i32,
                    v::FlowState::Replaced as i32,
                    v::FlowState::Enabled as i32
                ],
                "the retry replaced the first flow once"
            );
            // ADR-0185 step 05: what the hub relays of it is the complete enable as signed, never an ordinary enable.
            match hub.flow_relay("p").and_then(|r| r.command) {
                Some(v::command_request::Command::SpecialistFlowEnable(relayed)) => {
                    assert_eq!(relayed, second, "the whole signed enable, unchanged")
                }
                other => panic!("a pinned flow is relayed as a specialist enable: {other:?}"),
            }
            // ADR-0185 step 06: the hub's runner reads a pinned flow. It takes a card and names its history from the flow, and waits at
            // the give for the owner (no give reaches a machine) until the pins are checked at dispatch (steps 08 and 09).
            let (_link, mut rx) = hub.router().register_with_capabilities(
                "n2",
                vec![agora_protocol::handshake::FLOW_SHARED_V1.to_string()],
            );
            let card = |title: &str| {
                let _ = hub.board_call(
                    "n2",
                    &v::BoardCall {
                        tool: "task_create".into(),
                        arguments_json: format!(r#"{{"title":"{title}"}}"#),
                        ..list.clone()
                    },
                    now,
                );
            };
            let run_of = |hub: &Hub| hub.boards.flow("p").unwrap().1.run;
            let paused = |hub: &Hub| {
                let rt = run_of(hub);
                (
                    rt.state,
                    rt.task.clone(),
                    rt.run.as_ref().and_then(|r| r.paused),
                )
            };
            let gives = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
                let mut n = 0;
                while let Ok(sent) = rx.try_recv() {
                    if let crate::router::ToNode::Command { request, .. } = sent {
                        n += usize::from(format!("{request:?}").contains("flow_give: Some"));
                    }
                }
                n
            };
            let flow_history = |hub: &Hub| -> Vec<(String, String)> {
                hub.store()
                    .events_after(0, 10_000)
                    .unwrap()
                    .iter()
                    .filter_map(
                        |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                            Some(Body::TaskHistoryRecorded(h)) => h.entry,
                            _ => None,
                        },
                    )
                    .filter(|e| e.kind() == v::TaskHistoryKind::FlowStep)
                    .map(|e| (e.text, e.actor_agent_id))
                    .collect()
            };
            card("First");
            all_to_do(&hub, now);
            assert_eq!(
                hub.drive_shared_flows(now),
                2,
                "the take, then the pause at the give"
            );
            assert_eq!(
                paused(&hub),
                (
                    v::FlowState::Enabled,
                    Some("t-1".to_string()),
                    Some(agora_core::flow_run::Pause::Refused)
                )
            );
            assert_eq!(
                flow_history(&hub),
                [(
                    "take · taken · went back 0".to_string(),
                    "flow:lead-dev-b".to_string()
                )],
                "named from the pinned flow"
            );
            assert_eq!(
                hub.drive_shared_flows(now + 1000),
                0,
                "it waits for the owner"
            );
            assert_eq!(gives(&mut rx), 0, "no give reached a machine");
            // The same flow with the same pins enabled again goes on with that run.
            let again = pinned_with(
                "lead-dev-b",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                lead.clone(),
                vec![pin(2, ux)],
                5,
                "d1",
                true,
            );
            {
                let mut g = hub.lock();
                hub.shared_specialist_enable(&mut g, "p", &again, "owner", now)
                    .unwrap();
            }
            assert_eq!(
                paused(&hub).1.as_deref(),
                Some("t-1"),
                "the paused run resumes"
            );
            assert_eq!(paused(&hub).2, None, "an enable again clears the pause");
            assert_eq!(
                hub.drive_shared_flows(now + 1500),
                1,
                "and it waits at the give again"
            );
            assert!(paused(&hub).2.is_some());
            assert_eq!(gives(&mut rx), 0);
            // The owner stops the task paused at the give: its run ends and the flow goes on to the next card.
            let stop = v::CommandRequest {
                command: Some(v::command_request::Command::FlowStop(v::FlowStop {
                    project_id: "p".into(),
                    flow_sha256: ring::digest::digest(
                        &ring::digest::SHA256,
                        &flow_named("lead-dev-b"),
                    )
                    .as_ref()
                    .to_vec(),
                    task_id: "t-1".into(),
                })),
                ..Default::default()
            };
            hub.shared_flow_command(&stop, "owner", now)
                .unwrap()
                .unwrap();
            assert_eq!(
                paused(&hub),
                (v::FlowState::Enabled, None, None),
                "the run ended"
            );
            assert!(
                flow_history(&hub)
                    .iter()
                    .any(|(_, who)| who == "flow:lead-dev-b"),
                "the stop is named from the pinned flow"
            );
            // The same text enabled as an ordinary flow never resumes a pinned run: it starts afresh (fresh pins: `flow_faults_tests`).
            card("Second");
            // Only the new card: the stopped one would be the flow's again too (t-15828).
            to_do(&hub, "t-2", now);
            assert_eq!(hub.drive_shared_flows(now + 2000), 2);
            assert_eq!(paused(&hub).1.as_deref(), Some("t-2"));
            let flow = flow_named("lead-dev-b");
            let mut ordinary = v::FlowStatement {
                project_id: "p".into(),
                name: "lead-dev-b".into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow,
                bindings: vec![v::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(v::flow_role_binding::To::Agent(lead.clone())),
                }],
                team_version: 7,
                issued_at_ms: real,
                expires_at_ms: real + 60 * 60 * 1000,
                nonce: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
                signer_device_id: "d1".into(),
                ..Default::default()
            };
            ordinary.signature = key.sign(&agora_protocol::flow::message_of(&ordinary));
            hub.shared_flow_command(
                &v::CommandRequest {
                    command: Some(v::command_request::Command::FlowEnable(v::FlowEnable {
                        expected_team_version: 6,
                        statement: Some(ordinary),
                    })),
                    ..Default::default()
                },
                "owner",
                now,
            )
            .unwrap()
            .unwrap();
            assert_eq!(
                paused(&hub),
                (v::FlowState::Enabled, None, None),
                "an ordinary enable of the same text starts afresh"
            );
            // A pinned flow again, the one the restart below reads back.
            let third = pinned_with(
                "lead-dev-b",
                "cccccccccccccccccccccccccccccccc",
                lead.clone(),
                vec![pin(2, ux)],
                7,
                "d1",
                true,
            );
            {
                let mut g = hub.lock();
                hub.shared_specialist_enable(&mut g, "p", &third, "owner", now)
                    .unwrap();
            }
            assert_eq!(
                paused(&hub),
                (v::FlowState::Enabled, None, None),
                "a pinned enable over an ordinary run starts afresh too"
            );
            final_record = agora_protocol::flow::specialist_record(&third);
        }
        // Opened again: the board comes back with the pinned flow's record, not dropped as an unreadable statement.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _ = hub.board_call("n2", &list, now);
        let team = hub.boards.team("p");
        let kept = team
            .flow()
            .expect("the pinned flow is restored with the board");
        assert_eq!(kept.version, 8);
        assert_eq!(
            kept.statement, final_record,
            "the persisted record is byte for byte the one that was enabled"
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the pinned-give test does to the world before a check's answer is taken (ADR-0185 step 10).
    type Answered<'a> = &'a dyn Fn(&Hub, &mut NodeSession<&SqliteStore>);

    /// A step of the pinned-give test that changes the world; it may replace the machine's link (and so its receiver).
    type Later<'a> =
        &'a dyn Fn(
            &Hub,
            &mut NodeSession<&SqliteStore>,
        ) -> Option<tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>>;

    /// ADR-0185 step 08: a pinned flow's give is made only to the agent the owner pinned, while it holds the pinned specialist revision
    /// and runs the pinned run, on a machine that agreed `flow.specialists.v1`. Any other state of the pins pauses the run, sends
    /// nothing, and never gives the card to another member of the same role.
    #[test]
    fn a_pinned_give_goes_only_to_the_pinned_agent_holding_the_pinned_revision_and_running_the_pinned_run(
    ) {
        use agora_core::team::specialists::{Assignment, Change, Revision};
        use agora_core::team::AgentIdentity;
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let key = crate::devices::tests::Key::new();
        let flow = b"format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
            [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
            [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n\n\
            [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\ntimeout_s = 30\nnext = \"passed\"\n\n\
            [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n"
            .to_vec();
        assert!(agora_core::flow::parse(&flow).is_ok());
        let dev = v::TeamAgentIdentity {
            node_id: "n2".into(),
            agent_id: "dev".into(),
            first_run_id: vec![3; 16],
        };
        let identity = |agent: &str, first: u8| AgentIdentity {
            node: agora_core::NodeId::new("n2"),
            agent: agora_core::AgentId::new(agent),
            first_run: agora_core::RunId::new([first; 16]),
        };
        let call = |agent: &str, tool: &str, args: &str| v::BoardCall {
            from_agent: agent.into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        };
        let role =
            |agent: &str, first: u8, run: u8, version: u64, role: v::TeamRole| v::CommandRequest {
                command: Some(Cmd::TeamRoleSet(v::TeamRoleSet {
                    project_id: "p".into(),
                    expected_team_version: version,
                    agent: Some(v::TeamAgentIdentity {
                        node_id: "n2".into(),
                        agent_id: agent.into(),
                        first_run_id: vec![first; 16],
                    }),
                    expected_run_id: vec![run; 16],
                    change: Some(v::team_role_set::Change::Role(role as i32)),
                })),
                ..Default::default()
            };
        let both = || {
            vec![
                "task.dispatch".to_string(),
                agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
                agora_protocol::handshake::FLOW_SPECIALISTS_V1.to_string(),
            ]
        };
        // One hub with the leader, the pinned developer `dev` and another developer `other`, `dev` holding the UX specialist and the
        // owner's pinned enable of the flow for it; `after` then changes the world before the runner looks. Returns the gives the
        // machine was sent and the run's pause.
        let case_with = |tag: &str,
                         caps: Vec<String>,
                         after: &dyn Fn(&Hub, &mut NodeSession<&SqliteStore>),
                         mid: &dyn Fn(&Hub, &mut NodeSession<&SqliteStore>),
                         later: Later,
                         answered: Option<Answered>,
                         inflight: Option<Answered>| {
            let dir =
                std::env::temp_dir().join(format!("hub-pin-give-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
            let (link, mut rx) = hub.router().register_with_capabilities("n2", caps);
            let mut n2 = None;
            for node in ["n1", "n2"] {
                let mut session = open_session(&hub, &support, node);
                hub.ingest(&mut session, &online(node, 1)).unwrap();
                let seen = Event {
                    producer_id: node.into(),
                    seq: 2,
                    at_ms: 2,
                    body: Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                        checkout_id: format!("c-{node}"),
                        node_id: node.into(),
                        project_id: "p".into(),
                        path: "/project".into(),
                    })),
                };
                hub.ingest(&mut session, &seen.encode_to_vec()).unwrap();
                if node == "n2" {
                    for (seq, who, first, run) in
                        [(3, "lead", 1, 2), (4, "dev", 3, 4), (5, "other", 7, 8)]
                    {
                        let mut started = Event::decode(agent("n2", seq, who).as_slice()).unwrap();
                        if let Some(Body::AgentStarted(a)) = &mut started.body {
                            a.first_run_id = vec![first; 16];
                            a.run_id = vec![run; 16];
                        }
                        hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
                    }
                    n2 = Some(session);
                }
            }
            let mut n2 = n2.unwrap();
            let _ = hub.board_call("n2", &call("lead", "task_list", "{}"), now);
            crate::devices::Devices::new(hub.store())
                .register("owner", &key.register("d1", "phone", real), real)
                .unwrap();
            for (agent, first, run, version, r) in [
                ("lead", 1, 2, 0, v::TeamRole::Leader),
                ("dev", 3, 4, 1, v::TeamRole::Developer),
                ("other", 7, 8, 2, v::TeamRole::Developer),
            ] {
                hub.shared_team_command(&role(agent, first, run, version, r), "owner", now)
                    .unwrap()
                    .unwrap();
            }
            hub.boards
                .change_team("p", |t| {
                    t.apply_specialist(
                        3,
                        agora_mesh::specialists::change(v::specialist_request::Action::Create(
                            v::SpecialistDefinition {
                                name: "UX".into(),
                                icon: "palette".into(),
                                instructions: "Check focus".into(),
                                base: v::TeamRole::Developer as i32,
                                role: None,
                            },
                        ))
                        .unwrap(),
                    )
                })
                .unwrap();
            let ux = Revision { id: 4, revision: 4 };
            let run = agora_core::RunId::new([4; 16]);
            hub.boards
                .change_team("p", |t| {
                    t.apply_specialist(
                        4,
                        Change::Assign(identity("dev", 3), Assignment { role: ux, run }),
                    )
                })
                .unwrap();
            let _ = hub.board_call(
                "n2",
                &call("lead", "task_create", r#"{"title":"First"}"#),
                now,
            );
            all_to_do(&hub, now);
            let mut s = v::FlowStatement {
                project_id: "p".into(),
                name: "triage".into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow: flow.clone(),
                bindings: vec![v::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(v::flow_role_binding::To::Agent(dev.clone())),
                }],
                team_version: 6,
                issued_at_ms: real,
                expires_at_ms: real + 30 * 60 * 1000,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: "d1".into(),
                signature: vec![0; 64],
                ..Default::default()
            };
            let mut enable = v::SpecialistFlowEnable {
                statement: Some(s.clone()),
                pins: vec![v::SpecialistFlowBinding {
                    slot: "developer".into(),
                    role: Some(v::SpecialistRevision {
                        id: ux.id,
                        revision: ux.revision,
                    }),
                    run_id: vec![4; 16],
                }],
                expected_team_version: 5,
            };
            s.signature =
                key.sign(&agora_protocol::flow::specialist_message(&enable, now).unwrap());
            enable.statement = Some(s);
            {
                let mut g = hub.lock();
                hub.shared_specialist_enable(&mut g, "p", &enable, "owner", now)
                    .unwrap();
            }
            after(&hub, &mut n2);
            let _ = hub.drive_shared_flows(now);
            let _ = hub.drive_shared_flows(now + 1000);
            let mut given = Vec::new();
            while let Ok(sent) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = sent {
                    if let Some(Cmd::TaskDispatch(d)) = request.command {
                        given.push(d);
                    }
                }
            }
            let paused = hub
                .boards
                .flow("p")
                .and_then(|(_, f)| f.run.run.and_then(|r| r.paused));
            // The card was given: the agent claims it by the give's reference, the machine says so, the agent reports it, the world
            // changes (`later`), and the flow's check then goes out or the run waits for the owner.
            let mut checks = 0;
            let mut paused_at_check = None;
            let mut paused_waiting = None;
            let mut phase_after_answer = None;
            let mut inflight_result = None;
            if let (1, None) = (given.len(), paused) {
                let d = &given[0];
                let before = hub.boards.flow("p").unwrap().1.run;
                let mut c = call("dev", "task_claim", r#"{"task_id":"t-1"}"#);
                c.dispatch_ref.clone_from(&d.dispatch_ref);
                c.from_run_id = vec![4; 16];
                // ADR-0185 step 10: the world changes while the give is in flight, before its claim.
                if let Some(changed) = inflight {
                    changed(&hub, &mut n2);
                }
                let claimed = hub.board_call("n2", &c, now);
                if inflight.is_some() {
                    let _ = hub.drive_shared_flows(now + 500);
                    inflight_result = Some((
                        matches!(
                            claimed.verdict,
                            crate::board::Verdict::Done {
                                is_error: false,
                                ..
                            }
                        ),
                        hub.boards
                            .flow("p")
                            .and_then(|(_, f)| f.run.run.and_then(|r| r.paused)),
                    ));
                }
                hub.flow_give_answered(
                    "p",
                    &d.dispatch_ref,
                    &before,
                    crate::hub::flows::GiveAnswer::Done,
                    now,
                );
                // ADR-0185 step 10: the world changes while the run waits for the report, and the runner looks.
                mid(&hub, &mut n2);
                let _ = hub.drive_shared_flows(now + 1_000);
                paused_waiting = hub
                    .boards
                    .flow("p")
                    .and_then(|(_, f)| f.run.run.and_then(|r| r.paused));
                // t-10343: the owner's card shows the pause too, not only the board's copy of the run.
                if paused_waiting.is_some() {
                    assert_eq!(
                        hub.lock()
                            .view
                            .tasks
                            .get("p/t-1")
                            .and_then(|r| r.flow_run.as_ref())
                            .map(|r| r.state),
                        Some(agora_protocol::v1::TaskFlowRunState::Paused as i32),
                        "{tag}: the card of the paused run says paused"
                    );
                }
                let mut report = call(
                    "dev",
                    "task_complete",
                    r#"{"task_id":"t-1","summary":"done"}"#,
                );
                report.from_run_id = vec![4; 16];
                let _ = hub.board_call("n2", &report, now + 1_500);
                let replaced = later(&hub, &mut n2);
                let _ = hub.drive_shared_flows(now + 2_000);
                let mut rx = replaced.unwrap_or(rx);
                let mut check_run = None;
                while let Ok(sent) = rx.try_recv() {
                    if let crate::router::ToNode::Command { request, .. } = sent {
                        if let Some(Cmd::FlowCheckRun(sent)) = &request.command {
                            checks += 1;
                            check_run = <[u8; 16]>::try_from(sent.run_id.as_slice()).ok();
                        }
                    }
                }
                paused_at_check = hub
                    .boards
                    .flow("p")
                    .and_then(|(_, f)| f.run.run.and_then(|r| r.paused));
                // ADR-0185 step 10: the check's answer, after the world changed (`answered`).
                if let (Some(changed), Some(run_id), 1) = (answered, check_run, checks) {
                    changed(&hub, &mut n2);
                    hub.flow_check_answered(
                        "p",
                        run_id,
                        agora_mesh::flow_drive::Checked::Ran {
                            outcome: true,
                            tail: None,
                        },
                        now + 2_500,
                    );
                    phase_after_answer = hub.boards.flow("p").and_then(|(_, f)| {
                        f.run.run.map(|r| format!("{:?} {:?}", r.phase, r.paused))
                    });
                }
            }
            drop(link);
            drop(hub);
            let _ = std::fs::remove_dir_all(dir);
            (
                given,
                paused,
                checks,
                paused_at_check,
                paused_waiting,
                phase_after_answer,
                inflight_result,
            )
        };
        let case = |tag: &str,
                    caps: Vec<String>,
                    after: &dyn Fn(&Hub, &mut NodeSession<&SqliteStore>),
                    later: Later| {
            let (given, paused, checks, paused_at_check, ..) =
                case_with(tag, caps, after, &|_, _| {}, later, None, None);
            (given, paused, checks, paused_at_check)
        };
        let restart =
            |hub: &Hub, session: &mut NodeSession<&SqliteStore>, seq, first: u8, run: u8| {
                let mut again = Event::decode(agent("n2", seq, "dev").as_slice()).unwrap();
                if let Some(Body::AgentStarted(a)) = &mut again.body {
                    a.first_run_id = vec![first; 16];
                    a.run_id = vec![run; 16];
                }
                hub.ingest(session, &again.encode_to_vec()).unwrap();
            };
        // The pins hold: the card goes to `dev` alone, once, as the flow's give.
        let (given, paused, checks, paused_at_check) =
            case("good", both(), &|_, _| {}, &|_, _| None);
        assert_eq!(
            (checks, paused_at_check),
            (1, None),
            "the pinned flow's check goes out once, as an ordinary one"
        );
        assert_eq!(
            given
                .iter()
                .map(|d| (d.task_id.as_str(), d.agent_id.as_str(), d.by_user.as_str()))
                .collect::<Vec<_>>(),
            [("t-1", "dev", "flow:triage")]
        );
        assert!(given[0].flow_give.is_some() && !given[0].dispatch_ref.is_empty());
        assert_eq!(paused, None);
        // Each change of the world pauses the run and sends nothing: the card is never given to `other`, who runs and is a developer too.
        let refused = |what: &str,
                       caps: Vec<String>,
                       after: &dyn Fn(&Hub, &mut NodeSession<&SqliteStore>)| {
            let (given, paused, ..) = case(what, caps, after, &|_, _| None);
            assert!(given.is_empty(), "{what}: given to {given:?}");
            assert_eq!(paused, Some(agora_core::flow_run::Pause::Refused), "{what}");
        };
        refused("restarted", both(), &|hub, session| {
            restart(hub, session, 6, 3, 9)
        });
        refused("exited", both(), &|hub, session| {
            let exited = Event {
                producer_id: "n2".into(),
                seq: 6,
                at_ms: 6,
                body: Some(Body::AgentExited(v::AgentExited {
                    agent_id: "dev".into(),
                    exit_code: 0,
                    ..Default::default()
                })),
            };
            hub.ingest(session, &exited.encode_to_vec()).unwrap();
        });
        refused("cleared", both(), &|hub, _| {
            let version = hub.boards.team("p").version();
            let run = agora_core::RunId::new([4; 16]);
            hub.boards
                .change_team("p", |t| {
                    t.apply_specialist(
                        version,
                        Change::Clear(
                            identity("dev", 3),
                            Assignment {
                                role: Revision { id: 4, revision: 4 },
                                run,
                            },
                        ),
                    )
                })
                .unwrap();
        });
        refused(
            "no-word",
            vec![
                "task.dispatch".to_string(),
                agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
            ],
            &|_, _| {},
        );
        // The check: the pins must hold again when it goes out, and its machine must still agree on the word. Each waits for the owner
        // with nothing sent; the card stays with the agent who reported it.
        let held_up = |what: &str, later: Later| {
            let (given, paused, checks, paused_at_check) = case(what, both(), &|_, _| {}, later);
            assert_eq!((given.len(), paused), (1, None), "{what}: the give");
            assert_eq!(checks, 0, "{what}: a check was sent");
            assert_eq!(
                paused_at_check,
                Some(agora_core::flow_run::Pause::Refused),
                "{what}"
            );
        };
        held_up("agent restarted before the check", &|hub, session| {
            restart(hub, session, 6, 3, 9);
            None
        });
        held_up("assignment cleared before the check", &|hub, _| {
            let version = hub.boards.team("p").version();
            hub.boards
                .change_team("p", |t| {
                    t.apply_specialist(
                        version,
                        Change::Clear(
                            identity("dev", 3),
                            Assignment {
                                role: Revision { id: 4, revision: 4 },
                                run: agora_core::RunId::new([4; 16]),
                            },
                        ),
                    )
                })
                .unwrap();
            None
        });
        held_up(
            "machine lost the specialist word before the check",
            &|hub, _| {
                let (_link, rx) = hub.router().register_with_capabilities(
                    "n2",
                    vec![
                        "task.dispatch".to_string(),
                        agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
                    ],
                );
                std::mem::forget(_link);
                Some(rx)
            },
        );
        // ADR-0185 step 10: the pins are looked at before every step, so a run that WAITS for the report is paused too, not only one
        // about to give or check. Another run of the pinned agent: paused on the very pass that sees it.
        let (_, _, checks, _, paused_waiting, ..) = case_with(
            "waiting-restarted",
            both(),
            &|_, _| {},
            &|hub, session| restart(hub, session, 6, 3, 9),
            &|_, _| None,
            None,
            None,
        );
        assert_eq!(
            paused_waiting,
            Some(agora_core::flow_run::Pause::Refused),
            "a restarted agent pauses the waiting run at once"
        );
        assert_eq!(checks, 0);
        // The machine's process starts again, so its agents are not running yet (and their runs end): paused at once, no check.
        let (_, _, checks, _, paused_waiting, ..) = case_with(
            "waiting-machine-restarted",
            both(),
            &|_, _| {},
            &|hub, session| {
                hub.ingest(session, &online("n2", 6)).unwrap();
            },
            &|_, _| None,
            None,
            None,
        );
        assert_eq!(paused_waiting, Some(agora_core::flow_run::Pause::Refused));
        assert_eq!(checks, 0);
        // The pins go stale while the give is in flight (an assignment cleared before the claim): the claim is refused and the run is
        // paused although the give is still pending.
        let cleared = |hub: &Hub, _: &mut NodeSession<&SqliteStore>| {
            let version = hub.boards.team("p").version();
            hub.boards
                .change_team("p", |t| {
                    t.apply_specialist(
                        version,
                        Change::Clear(
                            identity("dev", 3),
                            Assignment {
                                role: Revision { id: 4, revision: 4 },
                                run: agora_core::RunId::new([4; 16]),
                            },
                        ),
                    )
                })
                .unwrap();
        };
        let (.., inflight) = case_with(
            "inflight-cleared",
            both(),
            &|_, _| {},
            &|_, _| {},
            &|_, _| None,
            None,
            Some(&cleared),
        );
        assert_eq!(
            inflight,
            Some((false, Some(agora_core::flow_run::Pause::Refused))),
            "a give in flight is not claimed under stale pins, and the run does not wait out the give"
        );
        // A pinned agent definitely changed (a pin cleared) while waiting: paused at once.
        let (_, _, checks, _, paused_waiting, ..) = case_with(
            "waiting-cleared",
            both(),
            &|_, _| {},
            &|hub, _| {
                let version = hub.boards.team("p").version();
                hub.boards
                    .change_team("p", |t| {
                        t.apply_specialist(
                            version,
                            Change::Clear(
                                identity("dev", 3),
                                Assignment {
                                    role: Revision { id: 4, revision: 4 },
                                    run: agora_core::RunId::new([4; 16]),
                                },
                            ),
                        )
                    })
                    .unwrap();
            },
            &|_, _| None,
            None,
            None,
        );
        assert_eq!(paused_waiting, Some(agora_core::flow_run::Pause::Refused));
        assert_eq!(checks, 0);
        // The check went out under pins that held; they go stale before its answer: the answer is taken as a refusal, pausing the run
        // waiting on that check in the same step. With the pins holding the same answer is taken and the run moves on.
        let answer = |what: &str, changed: Option<Answered>| {
            let (_, _, _, _, _, phase, _) = case_with(
                what,
                both(),
                &|_, _| {},
                &|_, _| {},
                &|_, _| None,
                changed,
                None,
            );
            phase.unwrap_or_default()
        };
        let taken = answer("answer-holds", Some(&|_, _| {}));
        assert!(
            !taken.contains("CheckSent"),
            "an answer under holding pins is taken: {taken}"
        );
        let dropped = answer(
            "answer-stale",
            Some(&|hub, session| restart(hub, session, 6, 3, 9)),
        );
        // The answer is taken as a refusal: the run is paused (refused) in that transaction, never left waiting for a result that was
        // thrown away, so enabling again (or the pin restored) starts a new check.
        assert!(
            dropped.contains("Some(Refused)") && !dropped.contains("Ended"),
            "an answer for a run with stale pins pauses it: {dropped}"
        );
    }

    /// t-2128 S7b: a machine that refuses the hub's team statement for keeping a newer version is said once per pair of versions, in the
    /// audit trail (and the log), off the router; a statement it takes clears it, so the same refusal later is said again. Any other
    /// answer, or none within the wait, says nothing.
    #[test]
    fn a_machines_refusal_of_an_older_team_is_said_once_and_cleared_when_it_takes_one() {
        use agora_protocol::v1 as v;
        let dir = std::env::temp_dir().join(format!("hub-team-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let param = |s: &str| v::ParamValue {
            value: Some(v::param_value::Value::Str(s.into())),
        };
        let int = |n: i64| v::ParamValue {
            value: Some(v::param_value::Value::Int(n)),
        };
        let refused = |kept: i64, stated: i64| v::CommandResponse {
            result: Some(v::command_response::Result::Err(v::ErrorInfo {
                code: "team.grant_refused".into(),
                params: [
                    ("project_id".to_string(), param("p")),
                    ("reason".to_string(), param("version")),
                    ("kept_version".to_string(), int(kept)),
                    ("team_version".to_string(), int(stated)),
                ]
                .into(),
            })),
            ..Default::default()
        };
        let taken = v::CommandResponse {
            result: Some(v::command_response::Result::Ok(v::CommandOk::default())),
            ..Default::default()
        };
        let other = v::CommandResponse {
            result: Some(v::command_response::Result::Err(v::ErrorInfo {
                code: "protocol.capability_missing".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        let rows = || {
            crate::audit::Audit::new(hub.store())
                .list(0, None, 100)
                .unwrap()
                .into_iter()
                .filter(|e| e.action == "TeamStatement")
                .map(|e| (e.node, e.project_id, e.outcome))
                .collect::<Vec<_>>()
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // Each answer through the hub's own wait, as `carry_team_statement` hands it on.
        let answer = |node: &str, stated: u64, response: Option<v::CommandResponse>| {
            runtime.block_on(async {
                let (tx, rx) = tokio::sync::oneshot::channel();
                hub.await_statement_answer(node, "p", stated, rx, Vec::new());
                match response {
                    Some(r) => tx.send(r).unwrap(),
                    None => drop(tx),
                }
                for _ in 0..50 {
                    tokio::task::yield_now().await;
                }
            });
        };
        let said = vec![(
            "n2".to_string(),
            "p".to_string(),
            "team.grant_refused".to_string(),
        )];
        answer("n2", 3, Some(refused(5, 3)));
        assert_eq!(rows(), said);
        // The same refusal at the next Welcome: not said again; another machine's is its own.
        answer("n2", 3, Some(refused(5, 3)));
        assert_eq!(rows(), said);
        answer("n3", 3, Some(other.clone()));
        answer("n3", 3, None);
        assert_eq!(rows(), said, "another answer, or none, says nothing");
        // A newer statement still below the kept one is a new pair; one the machine takes clears it.
        answer("n2", 4, Some(refused(5, 4)));
        assert_eq!(rows().len(), 2);
        answer("n2", 6, Some(taken));
        answer("n2", 4, Some(refused(5, 4)));
        assert_eq!(rows().len(), 3, "said again after the machine took one");
        // Nothing waits any more.
        assert_eq!(
            hub.statement_answers
                .waiting
                .load(std::sync::atomic::Ordering::Acquire),
            0
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two statements close together reach the machine the other way round: it keeps the newer one and refuses the older, and that is no
    /// machine ahead of its hub. One that keeps more than the hub ever stated is.
    #[test]
    fn a_statement_overtaken_on_its_way_is_no_refusal() {
        use agora_protocol::v1 as v;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let text = |s: &str| v::param_value::Value::Str(s.into());
        let number = v::param_value::Value::Int;
        let param = |value| v::ParamValue { value: Some(value) };
        let refused = |kept: i64, stated: i64| v::CommandResponse {
            result: Some(v::command_response::Result::Err(v::ErrorInfo {
                code: "team.grant_refused".into(),
                params: [
                    ("reason".to_string(), param(text("version"))),
                    ("kept_version".to_string(), param(number(kept))),
                    ("team_version".to_string(), param(number(stated))),
                ]
                .into(),
            })),
            ..Default::default()
        };
        let taken = v::CommandResponse {
            result: Some(v::command_response::Result::Ok(v::CommandOk::default())),
            ..Default::default()
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // Both stated, 3 before 4; the machine answers 4 first, then 3.
        let both = |third: v::CommandResponse, fourth: v::CommandResponse| {
            runtime.block_on(async {
                let (tx3, rx3) = tokio::sync::oneshot::channel();
                let (tx4, rx4) = tokio::sync::oneshot::channel();
                hub.await_statement_answer("n1", "p", 3, rx3, Vec::new());
                hub.await_statement_answer("n1", "p", 4, rx4, Vec::new());
                for (tx, answer) in [(tx4, fourth), (tx3, third)] {
                    tx.send(answer).unwrap();
                    for _ in 0..50 {
                        tokio::task::yield_now().await;
                    }
                }
            });
            crate::audit::Audit::new(hub.store())
                .list(0, None, 100)
                .unwrap()
                .into_iter()
                .filter(|e| e.action == "TeamStatement")
                .count()
        };
        assert_eq!(both(refused(4, 3), taken), 0, "the hub is at 4 itself");
        assert_eq!(both(refused(9, 3), refused(9, 4)), 2, "it keeps 9");
    }

    /// t-15832: a flow stopped and started again at once: the older statement's stop is not sent after the newer one's enable, whichever
    /// answer comes first, also when both statements are of one version.
    #[test]
    fn only_the_newest_statement_sends_the_flows() {
        use agora_protocol::v1 as v;
        use v::command_request::Command as C;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_link, mut rx) = hub.router().register_with_capabilities(
            "n1",
            vec![agora_protocol::handshake::FLOW_SHARED_V1.to_string()],
        );
        let request = |command| v::CommandRequest {
            command: Some(command),
            ..Default::default()
        };
        let stop = request(C::FlowStop(v::FlowStop {
            project_id: "p".into(),
            flow_sha256: vec![1; 32],
            ..Default::default()
        }));
        let enable = request(C::FlowEnable(v::FlowEnable::default()));
        let taken = v::CommandResponse {
            result: Some(v::command_response::Result::Ok(v::CommandOk::default())),
            ..Default::default()
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for (newer, newer_first) in [(5, true), (5, false), (4, true)] {
            runtime.block_on(async {
                let (tx4, rx4) = tokio::sync::oneshot::channel();
                let (tx5, rx5) = tokio::sync::oneshot::channel();
                hub.await_statement_answer("n1", "p", 4, rx4, vec![stop.clone()]);
                hub.await_statement_answer("n1", "p", newer, rx5, vec![enable.clone()]);
                let mut answers = vec![tx5, tx4];
                if !newer_first {
                    answers.reverse();
                }
                for tx in answers {
                    tx.send(taken.clone()).unwrap();
                    for _ in 0..50 {
                        tokio::task::yield_now().await;
                    }
                }
            });
            let mut sent = Vec::new();
            while let Ok(to) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = to {
                    sent.push(matches!(request.command, Some(C::FlowEnable(_))));
                }
            }
            assert_eq!(sent, [true], "the enable alone: {newer} {newer_first}");
        }
        // The newest one's answer never comes (the link went): the older one sends nothing, and the next statement, as each link makes
        // one, sends the whole list.
        let mut kinds = |answered: bool| {
            runtime.block_on(async {
                let (tx6, rx6) = tokio::sync::oneshot::channel();
                let (tx7, rx7) = tokio::sync::oneshot::channel();
                hub.await_statement_answer("n1", "p", 6, rx6, vec![stop.clone()]);
                let whole = vec![stop.clone(), enable.clone()];
                hub.await_statement_answer("n1", "p", 7, rx7, whole);
                if answered {
                    tx7.send(taken.clone()).unwrap();
                } else {
                    drop(tx7);
                }
                tx6.send(taken.clone()).unwrap();
                for _ in 0..50 {
                    tokio::task::yield_now().await;
                }
            });
            let mut sent = 0;
            while let Ok(to) = rx.try_recv() {
                sent += usize::from(matches!(to, crate::router::ToNode::Command { .. }));
            }
            sent
        };
        assert_eq!((kinds(false), kinds(true)), (0, 2));
    }

    /// ADR-0174: a machine's refusal of the hub's team is recorded once as the hub's `TeamStatementRefused` and kept for the owner's
    /// window; a statement it takes clears it; a refusal said again after the hub's start, or a take with nothing to clear, records
    /// nothing; forgetting the machine clears what it refused.
    #[test]
    fn a_machines_refusal_of_the_hubs_team_is_recorded_once_and_cleared() {
        use agora_protocol::v1 as v;
        let path =
            std::env::temp_dir().join(format!("agora-hub-team-refusals-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let sup = support();
        let param = |s: &str| v::ParamValue {
            value: Some(v::param_value::Value::Str(s.into())),
        };
        let int = |n: i64| v::ParamValue {
            value: Some(v::param_value::Value::Int(n)),
        };
        let refused = |kept: i64, stated: i64| v::CommandResponse {
            result: Some(v::command_response::Result::Err(v::ErrorInfo {
                code: "team.grant_refused".into(),
                params: [
                    ("reason".to_string(), param("version")),
                    ("kept_version".to_string(), int(kept)),
                    ("team_version".to_string(), int(stated)),
                ]
                .into(),
            })),
            ..Default::default()
        };
        let taken = || v::CommandResponse {
            result: Some(v::command_response::Result::Ok(v::CommandOk::default())),
            ..Default::default()
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // Each answer through the hub's own wait, then the serving loop's write.
        let answer = |hub: &Hub, node: &str, stated: u64, response: v::CommandResponse, at: u64| {
            runtime.block_on(async {
                let (tx, rx) = tokio::sync::oneshot::channel();
                hub.await_statement_answer(node, "github.com/acme/shop", stated, rx, Vec::new());
                tx.send(response).unwrap();
                for _ in 0..50 {
                    tokio::task::yield_now().await;
                }
            });
            hub.write_team_refusals(at);
        };
        let recorded = |hub: &Hub| {
            hub.store()
                .events_after(0, 1000)
                .unwrap()
                .into_iter()
                .filter_map(|e| match Event::decode(e.payload.as_slice()).ok()?.body {
                    Some(Body::TeamStatementRefused(r)) => Some((
                        e.producer,
                        r.node_id,
                        r.kept_version,
                        r.hub_version,
                        r.cleared,
                    )),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let held = |hub: &Hub| {
            hub.view()
                .0
                .team_refused_by("github.com/acme/shop")
                .into_iter()
                .map(|r| (r.node_id, r.kept_version, r.hub_version, r.since_ms))
                .collect::<Vec<_>>()
        };
        let row = |cleared: bool, kept: u64, stated: u64| {
            (
                RESERVED_HUB_ID.to_string(),
                "n2".to_string(),
                kept,
                stated,
                cleared,
            )
        };
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let mut s = open_session(&hub, &sup, "n2");
            hub.ingest(&mut s, &online("n2", 1)).unwrap();
            answer(&hub, "n2", 3, refused(5, 3), 100);
            assert_eq!(recorded(&hub), [row(false, 5, 3)]);
            assert_eq!(held(&hub), [("n2".to_string(), 5, 3, 100)]);
            // Said again at the next Welcome: nothing new.
            answer(&hub, "n2", 3, refused(5, 3), 110);
            assert_eq!(recorded(&hub).len(), 1);
            // Taken: cleared once; taken again: nothing to clear.
            answer(&hub, "n2", 6, taken(), 120);
            assert_eq!(recorded(&hub), [row(false, 5, 3), row(true, 5, 3)]);
            assert!(held(&hub).is_empty());
            answer(&hub, "n2", 6, taken(), 130);
            assert_eq!(recorded(&hub).len(), 2);
            // A new pair replaces nothing held and is recorded.
            answer(&hub, "n2", 4, refused(5, 4), 140);
            assert_eq!(held(&hub), [("n2".to_string(), 5, 4, 140)]);
            hub.node_disconnected("n2", 150).unwrap();
        }
        // A new hub process: what it said is gone, so the next Welcome says the refusal again, but the record holds it already.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert_eq!(held(&hub), [("n2".to_string(), 5, 4, 140)]);
        answer(&hub, "n2", 4, refused(5, 4), 200);
        assert_eq!(recorded(&hub).len(), 3, "not recorded twice");
        assert_eq!(
            held(&hub),
            [("n2".to_string(), 5, 4, 140)],
            "since its first saying"
        );
        // The machine is forgotten: what it refused is cleared.
        hub.forget_node("n2", false, 210).unwrap();
        assert_eq!(recorded(&hub).last(), Some(&row(true, 5, 4)));
        assert!(held(&hub).is_empty());
        hub.write_team_refusals(220);
        assert_eq!(recorded(&hub).len(), 4, "nothing owed after the forget");
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0169 Amendment A (t-6269 S3d-2b): the hub runs a shared project's flow with the runner a node's board uses. Each step is
    /// stored with the card change it makes and its `FLOW_STEP` history; a message goes to the team's agent on its machine, from `flow`;
    /// the run goes on from the last stored step after a restart; a step whose store fails is put back with its card; the budget and the
    /// expiry stop it (recorded with no person); and a run whose owner no longer has the signing device here waits, refused.
    #[test]
    fn the_hub_runs_a_shared_projects_flow_step_by_step_and_goes_on_after_a_restart() {
        use agora_mesh::broker::TaskStatus;
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let dir = std::env::temp_dir().join(format!("hub-flow-runner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let key = crate::devices::tests::Key::new();
        let flow = b"format = 1\nname = \"triage\"\nslots = []\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"tell\"\n\n\
            [[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"leader\"\ntext = \"Look at it.\"\nnext = \"hold\"\n\n\
            [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nseconds = 5\nnext = \"take\"\n\
            timeout = { to = \"park\", note = \"Nobody took it.\" }\n\n\
            [[steps]]\nid = \"park\"\nkind = \"move\"\ncolumn = \"blocked\"\nnext = \"take\"\n"
            .to_vec();
        assert!(agora_core::flow::parse(&flow).is_ok());
        let signed = |version: u64, expires: u64| {
            let mut s = v::FlowStatement {
                project_id: "p".into(),
                name: "triage".into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow: flow.clone(),
                bindings: Vec::new(),
                budget: Some(v::FlowBudget {
                    tasks: 2,
                    ..Default::default()
                }),
                team_version: version,
                issued_at_ms: real,
                expires_at_ms: expires,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: "d1".into(),
                ..Default::default()
            };
            s.signature = key.sign(&agora_protocol::flow::message_of(&s));
            v::CommandRequest {
                command: Some(Cmd::FlowEnable(v::FlowEnable {
                    expected_team_version: version - 1,
                    statement: Some(s),
                })),
                ..Default::default()
            }
        };
        let call = |tool: &str, args: &str| v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        };
        // The flow's history of each task, in order.
        let steps = |hub: &Hub, task: &str| -> Vec<(String, String, String)> {
            hub.store()
                .events_after(0, 10_000)
                .unwrap()
                .iter()
                .filter_map(
                    |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                        Some(Body::TaskHistoryRecorded(h)) if h.task_id == task => h.entry,
                        _ => None,
                    },
                )
                .filter(|e| e.kind() == v::TaskHistoryKind::FlowStep)
                .map(|e| (e.text, e.actor_user_id, e.actor_agent_id))
                .collect()
        };
        let flow_changes = |hub: &Hub| -> Vec<(i32, String)> {
            hub.store()
                .events_after(0, 10_000)
                .unwrap()
                .iter()
                .filter_map(
                    |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                        Some(Body::FlowChanged(c)) => Some((c.state, c.actor_person_id)),
                        _ => None,
                    },
                )
                .collect()
        };
        let at = |text: &str| {
            (
                text.to_string(),
                "owner".to_string(),
                "flow:triage".to_string(),
            )
        };
        // Each opening has its machines say again they are online, with the project and the leader running (`seq` past the last).
        let open_hub_with = |(s1, s2): (u64, u64), board_call: bool| {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let (link, rx) = hub.router().register_with_capabilities("n2", Vec::new());
            for (node, seq) in [("n1", s1), ("n2", s2)] {
                let mut session = open_session(&hub, &support, node);
                hub.ingest(&mut session, &online(node, seq)).unwrap();
                let checkout = Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: format!("c-{node}"),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                });
                let seen = Event {
                    producer_id: node.into(),
                    seq: seq + 1,
                    at_ms: seq + 1,
                    body: Some(checkout),
                };
                hub.ingest(&mut session, &seen.encode_to_vec()).unwrap();
                if node == "n2" {
                    let mut started =
                        Event::decode(agent("n2", seq + 2, "lead").as_slice()).unwrap();
                    if let Some(Body::AgentStarted(a)) = &mut started.body {
                        a.first_run_id = vec![1; 16];
                        a.run_id = vec![2; 16];
                    }
                    hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
                }
            }
            if board_call {
                let _ = hub.board_call("n2", &call("task_list", "{}"), now);
                assert!(hub.boards.has("p"), "the shared board");
            }
            (hub, link, rx)
        };
        let open_hub = |seqs: (u64, u64)| open_hub_with(seqs, true);
        // The flow's messages a machine was sent since the last look.
        let posts = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
            let mut got = Vec::new();
            while let Ok(sent) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = sent {
                    if let Some(Cmd::MeshPost(p)) = request.command {
                        got.push((p.to, p.body, p.origin, p.from_agent));
                    }
                }
            }
            got
        };
        // How many of them say that the flow stands still until its owner starts it again.
        let stops =
            |hub: &Hub, rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
                let told = posts(rx);
                // Its machine takes them; the next word to that agent waits for this (t-16565).
                let taken = v::CommandResponse {
                    result: Some(v::command_response::Result::Ok(v::CommandOk::default())),
                    ..Default::default()
                };
                for send in hub.take_notice_sends() {
                    hub.flow_notice_answered(send.owed, Some(&taken), now);
                }
                told.iter()
                    .filter(|(to, text, ..)| {
                        to == "lead"
                            && text.contains("when the person who started it starts it again")
                    })
                    .count()
            };
        // ADR-0176 (t-6467 step 3): the shared flow's use as the hub's view keeps it from its runner's own `FlowUseChanged`.
        let used = |hub: &Hub| {
            hub.view()
                .0
                .flow_use
                .get(&(String::new(), "p".to_string()))
                .map(|u| (u.tasks_taken, u.checks_this_hour))
        };
        let card = |hub: &Hub, task: &str| {
            let t = hub.boards.board_task("p", task).unwrap();
            (
                t.status,
                t.fields.map(|f| f.release_reason).unwrap_or_default(),
            )
        };
        {
            let (hub, _link, mut rx) = open_hub((1, 1));
            crate::devices::Devices::new(hub.store())
                .register("owner", &key.register("d1", "phone", real), real)
                .unwrap();
            // The project's leader, then two cards.
            let leader = v::CommandRequest {
                command: Some(Cmd::TeamRoleSet(v::TeamRoleSet {
                    project_id: "p".into(),
                    expected_team_version: 0,
                    agent: Some(v::TeamAgentIdentity {
                        node_id: "n2".into(),
                        agent_id: "lead".into(),
                        first_run_id: vec![1; 16],
                    }),
                    expected_run_id: vec![2; 16],
                    change: Some(v::team_role_set::Change::Role(v::TeamRole::Leader as i32)),
                })),
                ..Default::default()
            };
            hub.shared_team_command(&leader, "owner", now)
                .unwrap()
                .unwrap();
            for title in ["First", "Second"] {
                let _ = hub.board_call(
                    "n2",
                    &call("task_create", &format!(r#"{{"title":"{title}"}}"#)),
                    now,
                );
            }
            all_to_do(&hub, now);
            assert_eq!(hub.drive_shared_flows(now), 0, "no flow yet");
            hub.shared_flow_command(&signed(2, real + 30 * 60 * 1000), "owner", now)
                .unwrap()
                .unwrap();
            let _ = posts(&mut rx);
            // Take, message, then wait: three stored steps, and the leader told on its machine, from the flow.
            assert_eq!(hub.drive_shared_flows(now), 3);
            assert_eq!(
                steps(&hub, "t-1"),
                [
                    at("take · taken · went back 0"),
                    at("tell · messaged · went back 0")
                ]
            );
            assert_eq!(
                posts(&mut rx),
                [(
                    "lead".to_string(),
                    "[flow triage] Look at it. (task t-1)".to_string(),
                    "hub".to_string(),
                    "flow".to_string()
                )]
            );
            assert_eq!(hub.drive_shared_flows(now + 1000), 0, "it waits");
            assert_eq!(used(&hub), Some((1, 0)), "one task taken");
            let (_, f) = hub.boards.flow("p").unwrap();
            assert_eq!(f.run.task.as_deref(), Some("t-1"));
        }
        // t-6571 (t-6451's follow-up): opened again with no machine calling the board, the runner's start loads the board of the
        // enabled shared flow itself (from the hub's view of its flows), so the flow does not wait for a board call. Its run waits, so
        // nothing moves here; a second load finds nothing to do.
        {
            let (hub, _link, _rx) = open_hub_with((3, 4), false);
            assert!(!hub.boards.has("p"), "no machine has called the board");
            assert_eq!(hub.load_enabled_flow_boards(now + 1000), 1);
            let (_, f) = hub.boards.flow("p").expect("the enabled flow's board");
            assert_eq!(
                (f.run.state, f.run.task.as_deref()),
                (v::FlowState::Enabled, Some("t-1"))
            );
            assert_eq!(hub.drive_shared_flows(now + 1000), 0, "it waits");
            assert_eq!(hub.load_enabled_flow_boards(now + 1000), 0, "loaded once");
        }
        // Opened again: the run goes on from the step it stood at. Its wait times out and the card goes to Blocked; the next card is
        // taken, while a failed store puts the board and the run back.
        let (hub, _link, mut rx) = open_hub((5, 7));
        let (_, f) = hub.boards.flow("p").expect("restored with the board");
        assert_eq!(
            (f.run.state, f.run.task.as_deref(), f.by.as_str()),
            (v::FlowState::Enabled, Some("t-1"), "owner")
        );
        // t-15681: a card nobody holds waits by the clock, also while the hub's machine sleeps.
        hub.flows_slept(2000);
        assert_eq!(hub.boards.flow("p").unwrap().1, f);
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        assert_eq!(hub.drive_shared_flows(now + 6000), 0, "not stored");
        assert_eq!(
            card(&hub, "t-1"),
            (TaskStatus::Open, String::new()),
            "put back"
        );
        assert_eq!(
            hub.boards.flow("p").unwrap().1,
            f,
            "the run put back with it"
        );
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        assert!(hub.drive_shared_flows(now + 6000) >= 3);
        assert_eq!(card(&hub, "t-1"), (TaskStatus::Open, "blocked".to_string()));
        let parked = steps(&hub, "t-1");
        assert_eq!(
            parked[2..4],
            [
                at("hold · open · went back 0"),
                at("park · set_aside · went back 0")
            ]
        );
        assert_eq!(steps(&hub, "t-2")[0], at("take · taken · went back 0"));
        assert_eq!(posts(&mut rx).len(), 1, "the second card's message");
        // The second card parked too: two tasks taken, the budget is spent. The flow says so with no person.
        stops(&hub, &mut rx);
        hub.drive_shared_flows(now + 12_000);
        assert_eq!(card(&hub, "t-2"), (TaskStatus::Open, "blocked".to_string()));
        assert_eq!(
            hub.boards.flow("p").map(|(_, f)| f.run.state),
            Some(v::FlowState::BudgetSpent)
        );
        assert_eq!(used(&hub), Some((2, 0)), "paused, still in force");
        assert_eq!(
            flow_changes(&hub).last(),
            Some(&(v::FlowState::BudgetSpent as i32, String::new()))
        );
        // t-6451 (flows.md): a spent budget is told to the machines as a stop, as the expiry is, never as the owner's enable.
        assert!(
            matches!(
                hub.flow_relay("p").and_then(|r| r.command),
                Some(Cmd::FlowStop(ref s)) if s.project_id == "p"
            ),
            "{:?}",
            hub.flow_relay("p")
        );
        assert_eq!(hub.drive_shared_flows(now + 13_000), 0, "spent");
        // t-15681: the leader is told that the flow stands still, once.
        assert_eq!(stops(&hub, &mut rx), 1);
        hub.drive_shared_flows(now + 13_500);
        assert_eq!(stops(&hub, &mut rx), 0);
        // Enabled again (the same flow, at the next version, ending sooner): a fresh budget. A new card is taken; at its end the flow
        // expires.
        let _ = hub.board_call("n2", &call("task_create", r#"{"title":"Third"}"#), now);
        // Only the new card: the two parked ones would be the flow's again too (t-15815).
        to_do(&hub, "t-3", now);
        let expires = now + 20_000;
        hub.shared_flow_command(&signed(3, expires), "owner", now)
            .unwrap()
            .unwrap();
        assert_eq!(hub.drive_shared_flows(now + 13_000), 3);
        assert_eq!(steps(&hub, "t-3").len(), 2);
        assert_eq!(used(&hub), Some((1, 0)), "a fresh budget");
        hub.drive_shared_flows(expires);
        assert_eq!(
            hub.boards.flow("p").map(|(_, f)| f.run.state),
            Some(v::FlowState::Expired)
        );
        assert_eq!(
            flow_changes(&hub).last(),
            Some(&(v::FlowState::Expired as i32, String::new()))
        );
        assert_eq!(used(&hub), None, "gone with the flow");
        // After the flow's own message, which its machine takes first.
        assert_eq!(stops(&hub, &mut rx), 0);
        hub.drive_shared_flows(expires);
        assert_eq!(stops(&hub, &mut rx), 1, "its time is over: told, once");
        // Enabled again, its run goes on; with the signing device gone from this hub, it waits for the owner, refused, and takes
        // nothing more.
        hub.shared_flow_command(&signed(4, real + 30 * 60 * 1000), "owner", now)
            .unwrap()
            .unwrap();
        // t-15681: with an agent at the card, the time asleep does not count into its wait.
        let _ = hub.board_call("n2", &call("task_claim", r#"{"task_id":"t-3"}"#), now);
        let since = || match hub.boards.flow("p").unwrap().1.run.run.unwrap().phase {
            agora_core::flow_run::Phase::Waiting { since_ms } => since_ms,
            other => panic!("{other:?}"),
        };
        let waits_since = since();
        hub.flows_slept(2000);
        assert_eq!(since(), waits_since + 2000);
        // Revoked (as `agora hub devices revoke` leaves it): no longer the owner's device here.
        other
            .execute_batch("UPDATE user_devices SET revoked_ms = 1 WHERE device_id = 'd1';")
            .unwrap();
        let before = steps(&hub, "t-3").len();
        assert_eq!(
            hub.drive_shared_flows(now + 14_000),
            1,
            "the halt is written once"
        );
        let (_, f) = hub.boards.flow("p").unwrap();
        assert_eq!(
            (f.run.state, f.run.run.and_then(|r| r.paused)),
            (
                v::FlowState::Enabled,
                Some(agora_core::flow_run::Pause::Refused)
            )
        );
        // The machine takes what was said before.
        assert_eq!(stops(&hub, &mut rx), 0);
        assert_eq!(hub.drive_shared_flows(now + 15_000), 0);
        assert_eq!(stops(&hub, &mut rx), 1, "a paused task is told, once");
        assert_eq!(steps(&hub, "t-3").len(), before);
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0169 Amendment D (t-11088 b3a): the hub runs each flow in force on a shared board in turn, each with its own run: a card one
    /// flow's run holds is never taken by another (here a card with both labels goes to the flow enabled first, the other takes its own
    /// card); a Stop names its flow by hash and stops that one only, the other goes on; one with no hash (an older window's) stops every
    /// flow; and each flow's run comes back with the board after a restart.
    #[test]
    fn the_hub_runs_each_flow_in_force_on_its_own_and_never_one_card_in_two_runs() {
        use agora_core::team::TeamChange;
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let dir = std::env::temp_dir().join(format!("hub-flows-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let key = crate::devices::tests::Key::new();
        // A flow taking cards of one label and holding each until it is reported.
        let flow_of = |label: &str| {
            format!(
                "format = 1\nname = \"{label}s\"\nslots = []\n\n\
                 [[steps]]\nid = \"take\"\nkind = \"take\"\nlabel = \"{label}\"\nnext = \"hold\"\n\n\
                 [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
            )
            .into_bytes()
        };
        let statement = |label: &str, version: u64| {
            let flow = flow_of(label);
            assert!(agora_core::flow::parse(&flow).is_ok());
            let mut s = v::FlowStatement {
                project_id: "p".into(),
                name: format!("{label}s"),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow,
                team_version: version,
                issued_at_ms: real,
                expires_at_ms: real + 30 * 60 * 1000,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: "d1".into(),
                ..Default::default()
            };
            s.signature = key.sign(&agora_protocol::flow::message_of(&s));
            s
        };
        let sha_of = |label: &str| -> [u8; 32] {
            ring::digest::digest(&ring::digest::SHA256, &flow_of(label))
                .as_ref()
                .try_into()
                .unwrap()
        };
        let call = |tool: &str, args: &str| v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        };
        // Two machines see the project, so its board is shared and the hub keeps it.
        let open = |seq: u64| {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let link = hub.router().register_with_capabilities("n2", Vec::new());
            for node in ["n1", "n2"] {
                let mut session = open_session(&hub, &support, node);
                hub.ingest(&mut session, &online(node, seq)).unwrap();
                let seen = Event {
                    producer_id: node.into(),
                    seq: seq + 1,
                    at_ms: seq + 1,
                    body: Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                        checkout_id: format!("c-{node}"),
                        node_id: node.into(),
                        project_id: "p".into(),
                        path: "/project".into(),
                    })),
                };
                hub.ingest(&mut session, &seen.encode_to_vec()).unwrap();
                if node == "n2" {
                    let mut started =
                        Event::decode(agent("n2", seq + 2, "lead").as_slice()).unwrap();
                    if let Some(Body::AgentStarted(a)) = &mut started.body {
                        a.first_run_id = vec![1; 16];
                        a.run_id = vec![2; 16];
                    }
                    hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
                }
            }
            let _ = hub.board_call("n2", &call("task_list", "{}"), now);
            assert!(hub.boards.has("p"), "the shared board");
            (hub, link)
        };
        let run = |hub: &Hub, label: &str| {
            let (_, f) = hub.boards.flow_by("p", &sha_of(label)).unwrap();
            (f.run.state, f.run.task)
        };
        let stop = |sha: Vec<u8>| v::CommandRequest {
            command: Some(Cmd::FlowStop(v::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha,
                task_id: String::new(),
            })),
            ..Default::default()
        };
        {
            let (hub, _link) = open(1);
            crate::devices::Devices::new(hub.store())
                .register("owner", &key.register("d1", "phone", real), real)
                .unwrap();
            for (title, labels) in [
                ("Both", r#"["bug","feature"]"#),
                ("Bug", r#"["bug"]"#),
                ("Feature", r#"["feature"]"#),
            ] {
                let _ = hub.board_call(
                    "n2",
                    &call(
                        "task_create",
                        &format!(r#"{{"title":"{title}","labels":{labels}}}"#),
                    ),
                    now,
                );
            }
            all_to_do(&hub, now);
            // The bug flow as today's enable makes it; the feature flow beside it, as an enable that adds one will (b3b).
            let bugs = statement("bug", 1);
            hub.shared_flow_command(
                &v::CommandRequest {
                    command: Some(Cmd::FlowEnable(v::FlowEnable {
                        expected_team_version: 0,
                        statement: Some(bugs),
                    })),
                    ..Default::default()
                },
                "owner",
                now,
            )
            .unwrap()
            .unwrap();
            let features = crate::board::teams::flow_from_statement(
                &prost::Message::encode_to_vec(&statement("feature", 2)),
            )
            .unwrap();
            hub.boards
                .change_team("p", |t| {
                    t.apply(
                        1,
                        &TeamChange::FlowAdd {
                            flow: features,
                            ended: Vec::new(),
                        },
                    )
                })
                .unwrap();
            hub.boards.set_flow(
                "p",
                Some(crate::board::teams::HubFlow {
                    run: agora_mesh::flow_drive::FlowRuntime::enabled(sha_of("feature")),
                    by: "owner".into(),
                }),
            );
            hub.emit_for_test(
                Body::FlowChanged(v::FlowChanged {
                    project_id: "p".into(),
                    flow_sha256: sha_of("feature").to_vec(),
                    state: v::FlowState::Enabled as i32,
                    ..Default::default()
                }),
                now,
            )
            .unwrap();
            assert_eq!(
                hub.boards.enabled_flows(),
                [
                    ("p".to_string(), sha_of("bug")),
                    ("p".to_string(), sha_of("feature"))
                ],
                "both, in the order enabled"
            );
            // Each takes once and waits for the report: the card with both labels goes to the flow enabled first only.
            // Each takes its card and goes to its wait: two steps a flow.
            assert_eq!(hub.drive_shared_flows(now), 4);
            assert_eq!(
                run(&hub, "bug"),
                (v::FlowState::Enabled, Some("t-1".into()))
            );
            assert_eq!(
                run(&hub, "feature"),
                (v::FlowState::Enabled, Some("t-3".into()))
            );
            assert_eq!(hub.drive_shared_flows(now + 1000), 0, "both wait");
            let runs = hub.boards.flow_runs_now("p");
            assert_eq!(
                runs.keys().map(String::as_str).collect::<Vec<_>>(),
                ["t-1", "t-3"]
            );
            // Stop names one flow: the other is still enabled.
            hub.shared_flow_command(&stop(sha_of("feature").to_vec()), "owner", now + 1000)
                .unwrap()
                .unwrap();
            assert_eq!(run(&hub, "feature").0, v::FlowState::Stopped);
            assert_eq!(run(&hub, "bug").0, v::FlowState::Enabled);
            assert_eq!(
                hub.boards.enabled_flows(),
                [("p".to_string(), sha_of("bug"))]
            );
            // A hash that is no flow in force stops nothing; a hash of a wrong length is refused.
            assert!(hub
                .shared_flow_command(&stop(vec![7; 32]), "owner", now + 1000)
                .unwrap()
                .is_err());
            assert!(hub
                .shared_flow_command(&stop(vec![7; 3]), "owner", now + 1000)
                .unwrap()
                .is_err());
        }
        // Each flow's run comes back with the board.
        {
            let (hub, _link) = open(10);
            assert_eq!(hub.boards.team("p").flows().len(), 2);
            assert_eq!(
                run(&hub, "bug"),
                (v::FlowState::Enabled, Some("t-1".into()))
            );
            assert_eq!(
                run(&hub, "feature"),
                (v::FlowState::Stopped, Some("t-3".into()))
            );
            // A Stop with no hash (an older window's) stops every flow in force, one paused at its budget too (it would come back by
            // itself the next hour); then there is nothing to stop.
            let (_, mut spent) = hub.boards.flow_by("p", &sha_of("feature")).unwrap();
            spent.run.state = v::FlowState::BudgetSpent;
            hub.boards.set_flow("p", Some(spent));
            hub.shared_flow_command(&stop(Vec::new()), "owner", now + 2000)
                .unwrap()
                .unwrap();
            assert_eq!(run(&hub, "bug").0, v::FlowState::Stopped);
            assert_eq!(run(&hub, "feature").0, v::FlowState::Stopped);
            assert!(hub.boards.enabled_flows().is_empty());
            assert!(hub
                .shared_flow_command(&stop(Vec::new()), "owner", now + 2000)
                .unwrap()
                .is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0169 Amendment D (t-11088 b3b): a shared board with the owner's device, two machines (`n2` runs the leader, agreeing
    /// `caps`, or with no link at all for `None`) and a statement maker for a flow taking cards of one label, signed under the v1 domain
    /// (`replaces` `None`) or the v2 one (`Some`: empty adds the flow beside the others, else the hash of the flow it replaces).
    struct ManyFlows {
        hub: Hub,
        _link: Option<(
            crate::router::Registration,
            tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
        )>,
        key: crate::devices::tests::Key,
        real: u64,
        now: u64,
        dir: std::path::PathBuf,
    }

    impl ManyFlows {
        /// The caller holds a runtime entered ([`ManyFlows::runtime`]) for as long as it uses the hub.
        fn open(tag: &str, caps: Option<Vec<String>>) -> ManyFlows {
            use agora_protocol::v1 as v;
            let dir = std::env::temp_dir().join(format!("hub-many-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let support = support();
            let real = crate::server::now_ms();
            let now = real + crate::board::JOIN_WAIT_MS + 100;
            let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
            let link = caps.map(|caps| hub.router().register_with_capabilities("n2", caps));
            for node in ["n1", "n2"] {
                let mut session = open_session(&hub, &support, node);
                hub.ingest(&mut session, &online(node, 1)).unwrap();
                let seen = Event {
                    producer_id: node.into(),
                    seq: 2,
                    at_ms: 2,
                    body: Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                        checkout_id: format!("c-{node}"),
                        node_id: node.into(),
                        project_id: "p".into(),
                        path: "/project".into(),
                    })),
                };
                hub.ingest(&mut session, &seen.encode_to_vec()).unwrap();
                if node == "n2" {
                    let mut started = Event::decode(agent("n2", 3, "lead").as_slice()).unwrap();
                    if let Some(Body::AgentStarted(a)) = &mut started.body {
                        a.first_run_id = vec![1; 16];
                        a.run_id = vec![2; 16];
                    }
                    hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
                }
            }
            let _ = hub.board_call(
                "n2",
                &v::BoardCall {
                    from_agent: "lead".into(),
                    project_id: "p".into(),
                    tool: "task_list".into(),
                    arguments_json: "{}".into(),
                    ..Default::default()
                },
                now,
            );
            assert!(hub.boards.has("p"), "the shared board");
            let key = crate::devices::tests::Key::new();
            crate::devices::Devices::new(hub.store())
                .register("owner", &key.register("d1", "phone", real), real)
                .unwrap();
            ManyFlows {
                hub,
                _link: link,
                key,
                real,
                now,
                dir,
            }
        }

        fn runtime() -> tokio::runtime::Runtime {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
        }

        fn flow(label: &str) -> Vec<u8> {
            format!(
                "format = 1\nname = \"{label}s\"\nslots = []\n\n\
                 [[steps]]\nid = \"take\"\nkind = \"take\"\nlabel = \"{label}\"\nnext = \"hold\"\n\n\
                 [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
            )
            .into_bytes()
        }

        fn sha(label: &str) -> [u8; 32] {
            ring::digest::digest(&ring::digest::SHA256, &Self::flow(label))
                .as_ref()
                .try_into()
                .unwrap()
        }

        /// The owner's enable of the flow taking `label` cards, made against the team as it is now.
        fn enable(
            &self,
            label: &str,
            replaces: Option<Vec<u8>>,
        ) -> Result<agora_protocol::v1::FlowInfo, agora_protocol::Error> {
            use agora_protocol::v1 as v;
            let flow = Self::flow(label);
            let version = self.hub.boards.team("p").version();
            let mut s = v::FlowStatement {
                project_id: "p".into(),
                name: format!("{label}s"),
                flow_sha256: Self::sha(label).to_vec(),
                flow,
                team_version: version + 1,
                issued_at_ms: self.real,
                expires_at_ms: self.real + 30 * 60 * 1000,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: "d1".into(),
                replaces_flow_sha256: replaces.clone().unwrap_or_default(),
                ..Default::default()
            };
            s.signature = self.key.sign(&match replaces {
                None => agora_protocol::flow::message_of(&s),
                Some(_) => agora_protocol::flow::message_v2_of(&s),
            });
            self.hub
                .shared_flow_command(
                    &v::CommandRequest {
                        command: Some(v::command_request::Command::FlowEnable(v::FlowEnable {
                            expected_team_version: version,
                            statement: Some(s),
                        })),
                        ..Default::default()
                    },
                    "owner",
                    self.now,
                )
                .unwrap()
        }

        /// The labels of the flows in force on the board, in the order the team keeps them, with their runs' states.
        fn in_force(&self) -> Vec<(String, agora_protocol::v1::FlowState)> {
            self.hub
                .boards
                .flows("p")
                .into_iter()
                .map(|(kept, f)| {
                    let (statement, _) =
                        agora_protocol::flow::record_parts(&kept.statement).unwrap();
                    (
                        statement.name.trim_end_matches('s').to_string(),
                        f.run.state,
                    )
                })
                .collect()
        }
    }

    impl Drop for ManyFlows {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// ADR-0169 Amendment D (t-11088 b4c, agent-249's gate): with a team statement the hub relays to a machine that agreed
    /// `flow.many.v1` every flow in force, in the order enabled and each as the owner signed it (one stopped as its `FlowStop`), and to
    /// one that did not the flow enabled last only, exactly as before several flows were kept.
    #[test]
    fn the_hub_relays_every_flow_to_a_machine_that_keeps_several_and_the_last_to_an_older_one() {
        use agora_protocol::handshake::{FLOW_MANY_V1, FLOW_SHARED_V1, TEAM_LEADER_GIVE_V1};
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let runtime = ManyFlows::runtime();
        let _entered = runtime.enter();
        let words = |caps: &[&str]| caps.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        let mut many = ManyFlows::open(
            "relay",
            Some(words(&[TEAM_LEADER_GIVE_V1, FLOW_SHARED_V1, FLOW_MANY_V1])),
        );
        // n1 keeps the project's checkout and runs none of its agents: an older machine.
        let (_n1, mut rx1) = many
            .hub
            .router()
            .register_with_capabilities("n1", words(&[TEAM_LEADER_GIVE_V1, FLOW_SHARED_V1]));
        // What a machine was sent since the last look, its team statements answered (`answer`) or left without one.
        let sent = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
                    answer: bool| {
            runtime.block_on(async {
                let mut got = Vec::new();
                for _ in 0..4 {
                    while let Ok(sent) = rx.try_recv() {
                        let crate::router::ToNode::Command { request, reply, .. } = sent else {
                            continue;
                        };
                        if matches!(request.command, Some(Cmd::TeamStatement(_))) && answer {
                            let _ = reply.send(v::CommandResponse {
                                result: Some(v::command_response::Result::Ok(v::CommandOk {
                                    result: Some(v::command_ok::Result::Empty(v::Empty {})),
                                })),
                                ..Default::default()
                            });
                        }
                        got.push(*request);
                    }
                    for _ in 0..50 {
                        tokio::task::yield_now().await;
                    }
                }
                got
            })
        };
        let told = |got: &[v::CommandRequest]| -> Vec<(&'static str, String)> {
            got.iter()
                .map(|r| match &r.command {
                    Some(Cmd::TeamStatement(_)) => ("statement", String::new()),
                    Some(Cmd::FlowEnable(e)) => {
                        let s = e.statement.as_ref().unwrap();
                        ("enable", s.name.clone())
                    }
                    Some(Cmd::FlowStop(stop)) => {
                        let label = ["bug", "feature", "chore"]
                            .into_iter()
                            .find(|l| ManyFlows::sha(l).as_slice() == stop.flow_sha256.as_slice())
                            .unwrap_or("?");
                        ("stop", format!("{label}s"))
                    }
                    _ => ("other", String::new()),
                })
                .collect()
        };
        many.enable("bug", None).unwrap();
        many.enable("feature", Some(Vec::new())).unwrap();
        let chore = many.enable("chore", Some(Vec::new())).unwrap();
        let stop = v::CommandRequest {
            command: Some(Cmd::FlowStop(v::FlowStop {
                project_id: "p".into(),
                flow_sha256: chore.flow_sha256.clone(),
                task_id: String::new(),
            })),
            ..Default::default()
        };
        many.hub
            .shared_flow_command(&stop, "owner", many.now)
            .unwrap()
            .unwrap();
        let rx2 = &mut many._link.as_mut().unwrap().1;
        // What each change carried is left unanswered: only the Welcomes below are looked at.
        sent(rx2, false);
        sent(&mut rx1, false);
        many.hub.give_team_statements("n2");
        let n2 = sent(rx2, true);
        assert_eq!(
            told(&n2),
            [
                ("statement", String::new()),
                ("enable", "bugs".into()),
                ("enable", "features".into()),
                ("stop", "chores".into()),
            ],
            "every flow in force, in the order enabled"
        );
        let signed = |label: &str| {
            many.hub
                .boards
                .flows("p")
                .into_iter()
                .map(|(kept, _)| {
                    agora_protocol::flow::record_parts(&kept.statement)
                        .unwrap()
                        .0
                })
                .find(|s| s.name == format!("{label}s"))
                .unwrap()
        };
        for (request, label) in n2[1..3].iter().zip(["bug", "feature"]) {
            let Some(Cmd::FlowEnable(e)) = &request.command else {
                unreachable!()
            };
            assert_eq!(
                e.statement.as_ref(),
                Some(&signed(label)),
                "as the owner signed it"
            );
        }
        many.hub.give_team_statements("n1");
        let n1 = sent(&mut rx1, true);
        assert_eq!(
            told(&n1),
            [("statement", String::new()), ("stop", "chores".into())],
            "the flow enabled last only"
        );
        assert_eq!(
            n1[1].command,
            many.hub.flow_relay("p").and_then(|r| r.command),
            "as flow_relay gives it (the router names the request)"
        );
    }

    /// ADR-0169 Amendment D (t-11088 b3b): what a statement does to the flows in force comes from the domain its signature holds in.
    /// A v2 one with no replaced hash adds its flow beside the others; one naming a flow in force puts it in that flow's place and the
    /// others go on; a v1 one replaces them all. A flow that could take a card one staying in force could take is refused, and so is a
    /// ninth flow.
    #[test]
    fn the_hub_adds_a_flow_beside_the_others_or_replaces_one_as_its_signature_says() {
        use agora_protocol::v1::FlowState::{Enabled, Replaced};
        use agora_protocol::{Error, ErrorCode};
        let runtime = ManyFlows::runtime();
        let _entered = runtime.enter();
        let many = ManyFlows::open(
            "add",
            Some(vec![agora_protocol::handshake::FLOW_MANY_V1.to_string()]),
        );
        let sha = |label: &str| ManyFlows::sha(label).to_vec();
        many.enable("bug", None).unwrap();
        many.enable("feature", Some(Vec::new())).unwrap();
        assert_eq!(
            many.in_force(),
            [("bug".into(), Enabled), ("feature".into(), Enabled)]
        );
        assert_eq!(many.hub.boards.enabled_flows().len(), 2, "both run");
        // b3c: the hub's view keeps the first beside the last, for a window that asks for every flow.
        let beside = |many: &ManyFlows| {
            many.hub
                .view()
                .0
                .flows_beside
                .get(&(String::new(), "p".to_string()))
                .map(|b| b.iter().map(|(f, _)| f.name.clone()).collect::<Vec<_>>())
                .unwrap_or_default()
        };
        assert_eq!(beside(&many), ["bugs"]);
        // b4c: a machine that agreed `flow.many.v1` is relayed each flow in force as the owner signed it, in the order enabled; an older
        // one the flow enabled last only.
        let relayed = |requests: Vec<v1::CommandRequest>| {
            requests
                .into_iter()
                .map(|r| match r.command {
                    Some(v1::command_request::Command::FlowEnable(e)) => {
                        let s = e.statement.unwrap_or_default();
                        (s.name, s.replaces_flow_sha256.is_empty())
                    }
                    other => panic!("an enable: {other:?}"),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            relayed(many.hub.flows_relay("p")),
            [("bugs".to_string(), true), ("features".to_string(), true)]
        );
        assert_eq!(
            relayed(many.hub.flow_relay("p").into_iter().collect()),
            [("features".to_string(), true)]
        );
        // The same label as a flow in force: refused before anything changes.
        let version = many.hub.boards.team("p").version();
        let refused = many.enable("bug", Some(Vec::new())).unwrap_err();
        assert_eq!(
            refused,
            Error::new(ErrorCode::FlowStaleVersion),
            "the same flow twice"
        );
        assert_eq!(many.hub.boards.team("p").version(), version);
        // Replaces one: the other goes on, the replaced one is told replaced.
        many.enable("fix", Some(sha("bug"))).unwrap();
        assert_eq!(
            many.in_force(),
            [("feature".into(), Enabled), ("fix".into(), Enabled)]
        );
        let replaced: Vec<Vec<u8>> = many
            .hub
            .store()
            .events_after(0, 10_000)
            .unwrap()
            .iter()
            .filter_map(
                |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                    Some(Body::FlowChanged(c)) if c.state == Replaced as i32 => Some(c.flow_sha256),
                    _ => None,
                },
            )
            .collect();
        assert_eq!(replaced, [sha("bug")]);
        // t-15828: a card stopped in both is both flows' again by the person's one To do.
        let stopped = |hub: &Hub| {
            let runs = hub.boards.flows("p").into_iter();
            runs.map(|(_, f)| f.run.stopped).collect::<Vec<_>>()
        };
        let card = many
            .hub
            .board_edit(
                "owner",
                v1::BoardEdit {
                    project_id: "p".into(),
                    edit: Some(v1::board_edit::Edit::Create(v1::BoardTaskCreate {
                        title: "Stopped".into(),
                        ..Default::default()
                    })),
                },
                many.now,
            )
            .unwrap();
        for (_, mut flow) in many.hub.boards.flows("p") {
            flow.run.stopped = vec!["t-99".into(), card.clone()];
            many.hub.boards.set_flow("p", Some(flow));
        }
        let by_flow = v1::board_edit::Edit::Change(v1::BoardTaskChange {
            task_id: card.clone(),
            stage: Some(v1::TaskStage::Todo as i32),
            ..Default::default()
        });
        let flow = agora_mesh::broker::Mesh::FLOW_RELEASER;
        let view = many.hub.view().0;
        many.hub
            .boards
            .edit_board(&view, "p", flow, by_flow, many.now)
            .unwrap();
        assert!(stopped(&many.hub).iter().all(|s| s.contains(&card)));
        to_do(&many.hub, &card, many.now);
        assert_eq!(stopped(&many.hub), [["t-99"], ["t-99"]]);
        // A hash that is no flow in force is a stale view of the flows.
        assert_eq!(
            many.enable("chore", Some(vec![7; 32])).unwrap_err(),
            Error::new(ErrorCode::FlowStaleVersion)
        );
        // A v1 statement replaces them all.
        many.enable("all", None).unwrap();
        assert_eq!(many.in_force(), [("all".into(), Enabled)]);
        assert!(beside(&many).is_empty(), "each told replaced");
        // Up to eight: the ninth is refused with the limit.
        for n in 1..8 {
            many.enable(&format!("l{n}"), Some(Vec::new())).unwrap();
        }
        assert_eq!(many.in_force().len(), 8);
        assert_eq!(
            many.enable("l8", Some(Vec::new())).unwrap_err(),
            Error::new(ErrorCode::FlowTooMany).with("limit", "8")
        );
    }

    /// ADR-0169 Amendment D (t-11088 b3b, agent-249's read): a flow whose take could take a card that a flow staying in force could take
    /// is refused with that flow's name and the step. A stopped flow has ended, so it leaves the team as its successor comes and never
    /// blocks it; a flow paused at its budget has not ended (it resumes by itself the next hour), so it stays and still blocks.
    #[test]
    fn an_overlapping_flow_is_refused_but_a_stopped_one_never_blocks_its_successor_and_a_budget_spent_one_is_not_ended(
    ) {
        use agora_protocol::v1::{self as v, FlowState::Enabled};
        use agora_protocol::{Error, ErrorCode};
        let runtime = ManyFlows::runtime();
        let _entered = runtime.enter();
        let many = ManyFlows::open(
            "overlap",
            Some(vec![agora_protocol::handshake::FLOW_MANY_V1.to_string()]),
        );
        many.enable("bug", None).unwrap();
        // Another flow taking `bug` cards from To do, under another name.
        let flow = b"format = 1\nname = \"triage\"\nslots = []\n\n\
            [[steps]]\nid = \"pick\"\nkind = \"take\"\nlabel = \"bug\"\nnext = \"hold\"\n\n\
            [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"pick\"\n"
            .to_vec();
        let version = many.hub.boards.team("p").version();
        let mut s = v::FlowStatement {
            project_id: "p".into(),
            name: "triage".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            team_version: version + 1,
            issued_at_ms: many.real,
            expires_at_ms: many.real + 30 * 60 * 1000,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        s.signature = many.key.sign(&agora_protocol::flow::message_v2_of(&s));
        let triage = v::CommandRequest {
            command: Some(v::command_request::Command::FlowEnable(v::FlowEnable {
                expected_team_version: version,
                statement: Some(s),
            })),
            ..Default::default()
        };
        assert_eq!(
            many.hub
                .shared_flow_command(&triage, "owner", many.now)
                .unwrap()
                .unwrap_err(),
            Error::new(ErrorCode::FlowOverlap)
                .with("flow", "bugs")
                .with("step", "pick")
        );
        assert_eq!(
            many.hub.boards.team("p").version(),
            version,
            "nothing changed"
        );
        // Paused at its budget, the bug flow is still in force: still refused.
        let (_, mut spent) = many
            .hub
            .boards
            .flow_by("p", &ManyFlows::sha("bug"))
            .unwrap();
        spent.run.state = v::FlowState::BudgetSpent;
        many.hub.boards.set_flow("p", Some(spent));
        assert_eq!(
            many.hub
                .shared_flow_command(&triage, "owner", many.now)
                .unwrap()
                .unwrap_err()
                .code,
            ErrorCode::FlowOverlap
        );
        // Stopped, it has ended: the successor comes and the stopped flow leaves the team.
        let (_, mut stopped) = many
            .hub
            .boards
            .flow_by("p", &ManyFlows::sha("bug"))
            .unwrap();
        stopped.run.state = v::FlowState::Stopped;
        many.hub.boards.set_flow("p", Some(stopped));
        many.hub
            .shared_flow_command(&triage, "owner", many.now)
            .unwrap()
            .unwrap();
        assert_eq!(many.in_force(), [("triage".into(), Enabled)]);
        assert!(many
            .hub
            .boards
            .flow_by("p", &ManyFlows::sha("bug"))
            .is_none());
    }

    /// ADR-0169 Amendment D (t-11088 b3b, agent-249's read): the hub adds or replaces one flow among several only where every machine
    /// online running the project's agents agreed `flow.many.v1`, and at least one does; a statement that replaces them all is taken
    /// as before. A pinned enable replaces them all in its own domain, so a replaced hash beside it is refused.
    #[test]
    fn an_added_flow_needs_every_machine_online_with_the_projects_agents_to_have_agreed_flow_many_v1(
    ) {
        use agora_protocol::v1 as v;
        use agora_protocol::{Error, ErrorCode};
        let missing = Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::FLOW_MANY_V1);
        let runtime = ManyFlows::runtime();
        let _entered = runtime.enter();
        for (tag, caps) in [
            ("none", None),
            ("older", Some(vec!["task.dispatch".to_string()])),
        ] {
            let many = ManyFlows::open(tag, caps);
            many.enable("bug", None).unwrap();
            assert_eq!(
                many.enable("feature", Some(Vec::new())).unwrap_err(),
                missing,
                "{tag}"
            );
            assert_eq!(
                many.enable("fix", Some(ManyFlows::sha("bug").to_vec()))
                    .unwrap_err(),
                missing,
                "{tag}"
            );
            assert_eq!(many.in_force().len(), 1);
        }
        let many = ManyFlows::open("pinned", None);
        let flow = ManyFlows::flow("bug");
        let version = many.hub.boards.team("p").version();
        let enable = v::SpecialistFlowEnable {
            statement: Some(v::FlowStatement {
                project_id: "p".into(),
                name: "bugs".into(),
                flow_sha256: ManyFlows::sha("bug").to_vec(),
                flow,
                team_version: version + 1,
                issued_at_ms: many.real,
                expires_at_ms: many.real + 30 * 60 * 1000,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: "d1".into(),
                signature: vec![0; 64],
                replaces_flow_sha256: vec![7; 32],
                ..Default::default()
            }),
            pins: Vec::new(),
            expected_team_version: version,
        };
        let mut g = many.hub.lock();
        assert_eq!(
            many.hub
                .shared_specialist_enable(&mut g, "p", &enable, "owner", many.now)
                .unwrap_err(),
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "flow")
        );
    }

    /// ADR-0169 Amendment D (t-11088 b3a, agent-249's read) with ADR-0185: a pinned flow and an ordinary flow beside it each read their
    /// own record. Pins that went stale pause the pinned run only; the ordinary flow's run is not paused and keeps its card.
    #[test]
    fn stale_pins_pause_only_the_pinned_flow_and_never_an_ordinary_flow_beside_it() {
        use agora_core::team::specialists::{Assignment, Change, Revision};
        use agora_core::team::{AgentIdentity, TeamChange};
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let key = crate::devices::tests::Key::new();
        let pinned_flow = b"format = 1\nname = \"ux\"\nslots = [\"developer\"]\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nlabel = \"ux\"\nnext = \"give\"\n\n\
            [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
            [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
            .to_vec();
        let plain_flow = b"format = 1\nname = \"bugs\"\nslots = []\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nlabel = \"bug\"\nnext = \"hold\"\n\n\
            [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
            .to_vec();
        let sha = |flow: &[u8]| -> [u8; 32] {
            ring::digest::digest(&ring::digest::SHA256, flow)
                .as_ref()
                .try_into()
                .unwrap()
        };
        let identity = |agent: &str, first: u8| AgentIdentity {
            node: agora_core::NodeId::new("n2"),
            agent: agora_core::AgentId::new(agent),
            first_run: agora_core::RunId::new([first; 16]),
        };
        let call = |tool: &str, args: &str| v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!("hub-pin-beside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let (_link, _rx) = hub.router().register_with_capabilities(
            "n2",
            vec![
                "task.dispatch".to_string(),
                agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
                agora_protocol::handshake::FLOW_SPECIALISTS_V1.to_string(),
            ],
        );
        // Two machines see the project, so its board is shared and the hub keeps it.
        let mut session = None;
        for node in ["n1", "n2"] {
            let mut s = open_session(&hub, &support, node);
            hub.ingest(&mut s, &online(node, 1)).unwrap();
            let seen = Event {
                producer_id: node.into(),
                seq: 2,
                at_ms: 2,
                body: Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: format!("c-{node}"),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                })),
            };
            hub.ingest(&mut s, &seen.encode_to_vec()).unwrap();
            session = Some(s);
        }
        let mut session = session.unwrap();
        for (seq, who, first, run) in [(3, "lead", 1, 2), (4, "dev", 3, 4)] {
            let mut started = Event::decode(agent("n2", seq, who).as_slice()).unwrap();
            if let Some(Body::AgentStarted(a)) = &mut started.body {
                a.first_run_id = vec![first; 16];
                a.run_id = vec![run; 16];
            }
            hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
        }
        let _ = hub.board_call("n2", &call("task_list", "{}"), now);
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        for (agent, first, run, version, role) in [
            ("lead", 1u8, 2u8, 0u64, v::TeamRole::Leader),
            ("dev", 3, 4, 1, v::TeamRole::Developer),
        ] {
            let set = v::CommandRequest {
                command: Some(Cmd::TeamRoleSet(v::TeamRoleSet {
                    project_id: "p".into(),
                    expected_team_version: version,
                    agent: Some(v::TeamAgentIdentity {
                        node_id: "n2".into(),
                        agent_id: agent.into(),
                        first_run_id: vec![first; 16],
                    }),
                    expected_run_id: vec![run; 16],
                    change: Some(v::team_role_set::Change::Role(role as i32)),
                })),
                ..Default::default()
            };
            hub.shared_team_command(&set, "owner", now)
                .unwrap()
                .unwrap();
        }
        hub.boards
            .change_team("p", |t| {
                t.apply_specialist(
                    2,
                    agora_mesh::specialists::change(v::specialist_request::Action::Create(
                        v::SpecialistDefinition {
                            name: "UX".into(),
                            icon: "palette".into(),
                            instructions: "Check focus".into(),
                            base: v::TeamRole::Developer as i32,
                            role: None,
                        },
                    ))
                    .unwrap(),
                )
            })
            .unwrap();
        let ux = Revision { id: 3, revision: 3 };
        let pin_run = agora_core::RunId::new([4; 16]);
        hub.boards
            .change_team("p", |t| {
                t.apply_specialist(
                    3,
                    Change::Assign(
                        identity("dev", 3),
                        Assignment {
                            role: ux,
                            run: pin_run,
                        },
                    ),
                )
            })
            .unwrap();
        for (title, label) in [("Focus ring", "ux"), ("Crash", "bug")] {
            let _ = hub.board_call(
                "n2",
                &call(
                    "task_create",
                    &format!(r#"{{"title":"{title}","labels":["{label}"]}}"#),
                ),
                now,
            );
        }
        all_to_do(&hub, now);
        let statement = |flow: &[u8], name: &str, version: u64| v::FlowStatement {
            project_id: "p".into(),
            name: name.into(),
            flow_sha256: sha(flow).to_vec(),
            flow: flow.to_vec(),
            team_version: version,
            issued_at_ms: real,
            expires_at_ms: real + 30 * 60 * 1000,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            signature: vec![0; 64],
            ..Default::default()
        };
        // The pinned flow, as the owner enables it.
        let mut s = statement(&pinned_flow, "ux", 5);
        s.bindings = vec![v::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(v::flow_role_binding::To::Agent(v::TeamAgentIdentity {
                node_id: "n2".into(),
                agent_id: "dev".into(),
                first_run_id: vec![3; 16],
            })),
        }];
        let mut enable = v::SpecialistFlowEnable {
            statement: Some(s.clone()),
            pins: vec![v::SpecialistFlowBinding {
                slot: "developer".into(),
                role: Some(v::SpecialistRevision {
                    id: ux.id,
                    revision: ux.revision,
                }),
                run_id: vec![4; 16],
            }],
            expected_team_version: 4,
        };
        s.signature = key.sign(&agora_protocol::flow::specialist_message(&enable, now).unwrap());
        enable.statement = Some(s);
        {
            let mut g = hub.lock();
            hub.shared_specialist_enable(&mut g, "p", &enable, "owner", now)
                .unwrap();
        }
        // The ordinary flow beside it, as an enable that adds one will (b3b).
        let mut plain = statement(&plain_flow, "bugs", 6);
        plain.signature = key.sign(&agora_protocol::flow::message_of(&plain));
        let plain_kept =
            crate::board::teams::flow_from_statement(&prost::Message::encode_to_vec(&plain))
                .unwrap();
        hub.boards
            .change_team("p", |t| {
                t.apply(
                    5,
                    &TeamChange::FlowAdd {
                        flow: plain_kept,
                        ended: Vec::new(),
                    },
                )
            })
            .unwrap();
        hub.boards.set_flow(
            "p",
            Some(crate::board::teams::HubFlow {
                run: agora_mesh::flow_drive::FlowRuntime::enabled(sha(&plain_flow)),
                by: "owner".into(),
            }),
        );
        hub.emit_for_test(
            Body::FlowChanged(v::FlowChanged {
                project_id: "p".into(),
                flow_sha256: sha(&plain_flow).to_vec(),
                state: v::FlowState::Enabled as i32,
                ..Default::default()
            }),
            now,
        )
        .unwrap();
        let paused = |hub: &Hub, flow: &[u8]| {
            let (_, f) = hub.boards.flow_by("p", &sha(flow)).unwrap();
            (f.run.task, f.run.run.and_then(|r| r.paused))
        };
        // Each takes its own card; the pinned one is given to the pinned agent and waits for its claim.
        let _ = hub.drive_shared_flows(now);
        assert_eq!(paused(&hub, &pinned_flow), (Some("t-1".into()), None));
        assert_eq!(paused(&hub, &plain_flow), (Some("t-2".into()), None));
        // The pin is cleared: the pinned run pauses for the owner, the ordinary one does not.
        hub.boards
            .change_team("p", |t| {
                t.apply_specialist(
                    6,
                    Change::Clear(
                        identity("dev", 3),
                        Assignment {
                            role: ux,
                            run: pin_run,
                        },
                    ),
                )
            })
            .unwrap();
        let _ = hub.drive_shared_flows(now + 1000);
        assert_eq!(
            paused(&hub, &pinned_flow),
            (
                Some("t-1".into()),
                Some(agora_core::flow_run::Pause::Refused)
            )
        );
        assert_eq!(paused(&hub, &plain_flow), (Some("t-2".into()), None));
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-15676: a reviewer's no on a shared board: the claim that takes the work back carries the reviewer's reason and names the review
    /// task, which is closed in the same commit with a line in its history; the next report gets a review task of its own.
    #[test]
    fn a_shared_flows_refused_review_goes_back_with_its_reason_and_is_closed() {
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let key = crate::devices::tests::Key::new();
        let flow = b"format = 1\nname = \"work\"\nslots = [\"developer\", \"reader\"]\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
            [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
            [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"give-reader\"\n\
            given_back = { to = \"give\", max = 1 }\n\n\
            [[steps]]\nid = \"give-reader\"\nkind = \"give\"\nslot = \"reader\"\nnext = \"read\"\n\n\
            [[steps]]\nid = \"read\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n\
            given_back = { to = \"give\", note = \"Changes asked.\", max = 2 }\n"
            .to_vec();
        assert!(agora_core::flow::parse(&flow).is_ok());
        let dir = std::env::temp_dir().join(format!("hub-flow-no-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let (link, mut rx) = hub.router().register_with_capabilities(
            "n2",
            vec![
                "task.dispatch".to_string(),
                agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
            ],
        );
        let support = support();
        for node in ["n1", "n2"] {
            let mut session = open_session(&hub, &support, node);
            hub.ingest(&mut session, &online(node, 1)).unwrap();
            let seen = Event {
                producer_id: node.into(),
                seq: 2,
                at_ms: 2,
                body: Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: format!("c-{node}"),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                })),
            };
            hub.ingest(&mut session, &seen.encode_to_vec()).unwrap();
            if node == "n2" {
                for (seq, who, first, run) in [(3, "lead", 1, 2), (4, "dev", 3, 4)] {
                    let mut started = Event::decode(agent("n2", seq, who).as_slice()).unwrap();
                    if let Some(Body::AgentStarted(a)) = &mut started.body {
                        a.first_run_id = vec![first; 16];
                        a.run_id = vec![run; 16];
                    }
                    hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
                }
            }
        }
        let call = |agent: &str, run: u8, tool: &str, args: serde_json::Value, reference: &[u8]| {
            let answer = hub.board_call(
                "n2",
                &v::BoardCall {
                    from_agent: agent.into(),
                    project_id: "p".into(),
                    tool: tool.into(),
                    arguments_json: args.to_string(),
                    dispatch_ref: reference.to_vec(),
                    from_run_id: vec![run; 16],
                    ..Default::default()
                },
                now,
            );
            match answer.verdict {
                crate::board::Verdict::Done {
                    result,
                    is_error: false,
                } => serde_json::from_str::<serde_json::Value>(
                    result["content"][0]["text"].as_str().unwrap(),
                )
                .unwrap_or_default(),
                other => panic!("{tool}: {other:?}"),
            }
        };
        let json = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        call("lead", 2, "task_list", json("{}"), &[]);
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let identity = |agent: &str, first: u8| v::TeamAgentIdentity {
            node_id: "n2".into(),
            agent_id: agent.into(),
            first_run_id: vec![first; 16],
        };
        for (version, (who, first, run, role)) in [
            ("lead", 1, 2, v::TeamRole::Leader),
            ("dev", 3, 4, v::TeamRole::Developer),
        ]
        .into_iter()
        .enumerate()
        {
            let set = v::CommandRequest {
                command: Some(Cmd::TeamRoleSet(v::TeamRoleSet {
                    project_id: "p".into(),
                    expected_team_version: version as u64,
                    agent: Some(identity(who, first)),
                    expected_run_id: vec![run; 16],
                    change: Some(v::team_role_set::Change::Role(role as i32)),
                })),
                ..Default::default()
            };
            hub.shared_team_command(&set, "owner", now)
                .unwrap()
                .unwrap();
        }
        let made = v::BoardEdit {
            project_id: "p".into(),
            edit: Some(v::board_edit::Edit::Create(v::BoardTaskCreate {
                title: "Work".into(),
                stage: v::TaskStage::Todo as i32,
                ..Default::default()
            })),
        };
        hub.board_edit("owner", made, now).unwrap();
        let bound = |slot: &str, agent: v::TeamAgentIdentity| v::FlowRoleBinding {
            slot: slot.into(),
            to: Some(v::flow_role_binding::To::Agent(agent)),
        };
        let mut s = v::FlowStatement {
            project_id: "p".into(),
            name: "work".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow: flow.clone(),
            bindings: vec![
                bound("developer", identity("dev", 3)),
                bound("reader", identity("lead", 1)),
            ],
            team_version: 3,
            issued_at_ms: real,
            expires_at_ms: real + 12 * 60 * 60 * 1000,
            nonce: "0".repeat(32),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        s.signature = key.sign(&agora_protocol::flow::message_of(&s));
        let enable = v::CommandRequest {
            command: Some(Cmd::FlowEnable(v::FlowEnable {
                expected_team_version: 2,
                statement: Some(s),
            })),
            ..Default::default()
        };
        hub.shared_flow_command(&enable, "owner", now)
            .unwrap()
            .unwrap();
        // The next give the machine is sent, claimed as the machine claims it: the card and the hub's answer.
        let mut at = now;
        let mut give = |to: &str, run: u8| {
            at += 1000;
            hub.drive_shared_flows(at);
            while let Ok(sent) = rx.try_recv() {
                let crate::router::ToNode::Command { request, .. } = sent else {
                    continue;
                };
                if let Some(Cmd::TaskDispatch(d)) = request.command {
                    assert_eq!(d.agent_id, to);
                    let id = serde_json::json!({ "task_id": d.task_id });
                    // The other agent claims it first and is refused: the card and a refused review stand as they were.
                    let (other, other_run) = if to == "dev" { ("lead", 2) } else { ("dev", 4) };
                    let before = hub.boards.snapshot("p", 0);
                    let refused = hub.board_call(
                        "n2",
                        &v::BoardCall {
                            from_agent: other.into(),
                            project_id: "p".into(),
                            tool: "task_claim".into(),
                            arguments_json: id.to_string(),
                            dispatch_ref: d.dispatch_ref.clone(),
                            from_run_id: vec![other_run; 16],
                            ..Default::default()
                        },
                        now,
                    );
                    assert!(!matches!(
                        refused.verdict,
                        crate::board::Verdict::Done {
                            is_error: false,
                            ..
                        }
                    ));
                    assert_eq!(hub.boards.snapshot("p", 0), before);
                    return (
                        d.task_id.clone(),
                        call(to, run, "task_claim", id, &d.dispatch_ref),
                    );
                }
            }
            panic!("no give to {to}");
        };
        let report = |agent: &str, run: u8, id: &str| {
            let args = serde_json::json!({ "task_id": id, "summary": "done" });
            call(agent, run, "task_complete", args, &[]);
        };
        let (work, answer) = give("dev", 4);
        assert!(answer["flow_given_back"].is_null(), "{answer}");
        // t-15894: why its agent gave the card back goes along with the next give, once, and is no longer on the card.
        let no = serde_json::json!({ "task_id": work, "reason": "no access to the server" });
        call("dev", 4, "task_release", no, &[]);
        // t-15921: the claims `give` tries first are refused here too, though the run still waits for the card given back.
        let (same, answer) = give("dev", 4);
        assert_eq!(same, work);
        assert_eq!(
            answer["flow_given_back"].as_str(),
            Some("no access to the server")
        );
        let fields = hub.boards.board_task("p", &work).unwrap().fields.unwrap();
        assert_eq!((&*fields.release_reason, &*fields.released_by), ("", ""));
        assert!(answer["flow_review_task"].is_null(), "{answer}");
        report("dev", 4, &work);
        let (first, answer) = give("lead", 2);
        assert_ne!(first, work);
        assert_eq!(answer["flow_reviews"].as_str(), Some(work.as_str()));
        assert!(answer["flow_review_task"].is_null(), "{answer}");
        let no = serde_json::json!({ "task_id": first, "reason": "line 4 is wrong" });
        call("lead", 2, "task_release", no, &[]);
        let (again, answer) = give("dev", 4);
        assert_eq!(again, work);
        assert!(answer["flow_given_back"].is_null(), "{answer}");
        assert_eq!(
            (
                answer["flow_note"].as_str(),
                answer["flow_review_note"].as_str(),
                answer["flow_review_task"].as_str()
            ),
            (
                Some("Changes asked."),
                Some("line 4 is wrong"),
                Some(first.as_str())
            ),
            "{answer}"
        );
        let closed = hub.boards.board_task("p", &first).unwrap().fields.unwrap();
        assert!(closed.archived && closed.release_reason == "line 4 is wrong");
        let lines: Vec<(v::TaskHistoryKind, String)> = hub
            .store()
            .events_after(0, 10_000)
            .unwrap()
            .iter()
            .filter_map(
                |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                    Some(Body::TaskHistoryRecorded(h)) if h.task_id == first => h.entry,
                    _ => None,
                },
            )
            .map(|e| (e.kind(), e.actor_agent_id))
            .collect();
        assert!(
            lines.contains(&(v::TaskHistoryKind::Archived, "flow:work".to_string())),
            "{lines:?}"
        );
        report("dev", 4, &work);
        let (second, answer) = give("lead", 2);
        assert!(second != first && second != work);
        assert!(answer["flow_review_task"].is_null(), "{answer}");
        // t-15895: two hours after the wait began the leader hears that nobody reported this review, once; an hour in which the reviewer's
        // machine was not connected is not counted.
        const HOUR: u64 = 60 * 60 * 1000;
        let began = at + 1000;
        let told = |after: u64| {
            hub.drive_shared_flows(began + after);
            let run = hub.boards.flow("p").unwrap().1.run.run.unwrap();
            run.loops.values().map(|n| u32::from(*n)).sum::<u32>()
        };
        let before = told(0);
        assert_eq!(told(HOUR), before);
        drop(link);
        assert_eq!(told(2 * HOUR), before, "away for the second hour");
        let (_link, mut rx) = hub.router().register("n2");
        assert_eq!(told(3 * HOUR - 1), before);
        assert_eq!(told(3 * HOUR), before + 1);
        assert_eq!(told(5 * HOUR), before + 1, "once");
        let mut said = Vec::new();
        while let Ok(sent) = rx.try_recv() {
            if let crate::router::ToNode::Command { request, .. } = sent {
                said.push(format!("{:?}", request.command));
            }
        }
        let late = |s: &&String| s.contains("with n2/lead for two hours and is not reported");
        assert_eq!(said.iter().filter(late).count(), 1, "{said:?}");
        let held = hub.boards.board_task("p", &second).unwrap();
        assert_eq!(
            held.owner.unwrap().as_str(),
            "n2/lead",
            "nothing is taken away"
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3b): the hub gives a shared flow's task to the first agent bound to the slot on a
    /// machine that agreed on `flow.shared.v1` (none such: the give waits), with a reference bound to the run; until it is answered it
    /// gives nothing more. The machine's claim with that reference stores the run with the give in it and the give's history; a claim
    /// whose flow stopped meanwhile moves nothing. A refusal pauses the run, refused, once; a give that may go later is tried again.
    #[test]
    fn the_hub_gives_a_shared_flows_task_and_the_machines_claim_stores_the_run() {
        use agora_mesh::broker::TaskStatus;
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let key = crate::devices::tests::Key::new();
        let flow = b"format = 1\nname = \"triage\"\nslots = [\"developer\"]\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
            [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
            [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n\n\
            [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\ntimeout_s = 30\nnext = \"passed\"\n\n\
            [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = { to = \"give\", max = 1, note = \"Run it again.\", tail = true }\n"
            .to_vec();
        assert!(agora_core::flow::parse(&flow).is_ok());
        let sha = ring::digest::digest(&ring::digest::SHA256, &flow)
            .as_ref()
            .to_vec();
        // The owner enables the flow at team version `version` (the same flow again resumes its run).
        let enable = |version: u64| {
            let mut s = v::FlowStatement {
                project_id: "p".into(),
                name: "triage".into(),
                flow_sha256: sha.clone(),
                flow: flow.clone(),
                bindings: vec![v::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(v::flow_role_binding::To::Role(
                        v::TeamRole::Developer as i32,
                    )),
                }],
                team_version: version + 1,
                issued_at_ms: real,
                expires_at_ms: real + 30 * 60 * 1000,
                nonce: format!("{version:032x}"),
                signer_device_id: "d1".into(),
                ..Default::default()
            };
            s.signature = key.sign(&agora_protocol::flow::message_of(&s));
            v::CommandRequest {
                command: Some(Cmd::FlowEnable(v::FlowEnable {
                    expected_team_version: version,
                    statement: Some(s),
                })),
                ..Default::default()
            }
        };
        let call = |agent: &str, tool: &str, args: &str| v::BoardCall {
            from_agent: agent.into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        };
        let role =
            |agent: &str, first: u8, run: u8, version: u64, role: v::TeamRole| v::CommandRequest {
                command: Some(Cmd::TeamRoleSet(v::TeamRoleSet {
                    project_id: "p".into(),
                    expected_team_version: version,
                    agent: Some(v::TeamAgentIdentity {
                        node_id: "n2".into(),
                        agent_id: agent.into(),
                        first_run_id: vec![first; 16],
                    }),
                    expected_run_id: vec![run; 16],
                    change: Some(v::team_role_set::Change::Role(role as i32)),
                })),
                ..Default::default()
            };
        // A hub whose machine n2 (with `caps`) runs the leader and a developer, the flow enabled on card t-1.
        // t-6624: with `busy`, a second developer `a-dev` (ordered before `dev` in the team) holds card t-1, and the flow's card is t-2.
        let open_with = |tag: &str, caps: Vec<String>, busy: bool| {
            let dir =
                std::env::temp_dir().join(format!("hub-flow-give-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
            let (link, rx) = hub.router().register_with_capabilities("n2", caps);
            for node in ["n1", "n2"] {
                let mut session = open_session(&hub, &support, node);
                hub.ingest(&mut session, &online(node, 1)).unwrap();
                let seen = Event {
                    producer_id: node.into(),
                    seq: 2,
                    at_ms: 2,
                    body: Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                        checkout_id: format!("c-{node}"),
                        node_id: node.into(),
                        project_id: "p".into(),
                        path: "/project".into(),
                    })),
                };
                hub.ingest(&mut session, &seen.encode_to_vec()).unwrap();
                if node == "n2" {
                    let mut agents = vec![(3, "lead", 1, 2), (4, "dev", 3, 4)];
                    if busy {
                        agents.push((5, "a-dev", 5, 6));
                    }
                    for (seq, who, first, run) in agents {
                        let mut started = Event::decode(agent("n2", seq, who).as_slice()).unwrap();
                        if let Some(Body::AgentStarted(a)) = &mut started.body {
                            a.first_run_id = vec![first; 16];
                            a.run_id = vec![run; 16];
                        }
                        hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
                    }
                }
            }
            let _ = hub.board_call("n2", &call("lead", "task_list", "{}"), now);
            crate::devices::Devices::new(hub.store())
                .register("owner", &key.register("d1", "phone", real), real)
                .unwrap();
            hub.shared_team_command(&role("lead", 1, 2, 0, v::TeamRole::Leader), "owner", now)
                .unwrap()
                .unwrap();
            hub.shared_team_command(&role("dev", 3, 4, 1, v::TeamRole::Developer), "owner", now)
                .unwrap()
                .unwrap();
            if busy {
                hub.shared_team_command(
                    &role("a-dev", 5, 6, 2, v::TeamRole::Developer),
                    "owner",
                    now,
                )
                .unwrap()
                .unwrap();
                let _ = hub.board_call(
                    "n2",
                    &call("lead", "task_create", r#"{"title":"Other"}"#),
                    now,
                );
                let mut held = call("a-dev", "task_claim", r#"{"task_id":"t-1"}"#);
                held.from_run_id = vec![6; 16];
                let _ = hub.board_call("n2", &held, now);
            }
            let _ = hub.board_call(
                "n2",
                &call("lead", "task_create", r#"{"title":"First"}"#),
                now,
            );
            all_to_do(&hub, now);
            hub.shared_flow_command(&enable(if busy { 3 } else { 2 }), "owner", now)
                .unwrap()
                .unwrap();
            (hub, link, rx, dir)
        };
        let open = |tag: &str, caps: Vec<String>| open_with(tag, caps, false);
        // The flow's gives a machine was sent since the last look.
        let gives = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
            let mut got = Vec::new();
            while let Ok(sent) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = sent {
                    if let Some(Cmd::TaskDispatch(d)) = request.command {
                        got.push(d);
                    }
                }
            }
            got
        };
        let claim = |hub: &Hub, d: &v::TaskDispatch| {
            let mut c = call("dev", "task_claim", r#"{"task_id":"t-1"}"#);
            c.dispatch_ref.clone_from(&d.dispatch_ref);
            c.from_run_id = vec![4; 16];
            hub.board_call("n2", &c, now)
        };
        let ok = |a: &crate::board::Answer| {
            matches!(
                a.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            )
        };
        let given_steps = |hub: &Hub| -> Vec<String> {
            hub.store()
                .events_after(0, 10_000)
                .unwrap()
                .iter()
                .filter_map(
                    |row| match Event::decode(row.payload.as_slice()).unwrap().body {
                        Some(Body::TaskHistoryRecorded(h)) if h.task_id == "t-1" => h.entry,
                        _ => None,
                    },
                )
                .filter(|e| e.kind() == v::TaskHistoryKind::FlowStep)
                .map(|e| e.text)
                .collect()
        };
        let paused = |hub: &Hub| {
            hub.boards
                .flow("p")
                .and_then(|(_, f)| f.run.run.and_then(|r| r.paused))
        };

        // t-6624 (t-6269's follow-up): the give's candidates hold no card first, by the shared board's own owner ids (`node/agent`): the
        // idle developer is given the task before the one ordered first that holds a card.
        let (hub, _link, mut rx, dir) = open_with(
            "busy",
            vec![
                "task.dispatch".to_string(),
                agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
            ],
            true,
        );
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Claimed,
            "a-dev holds t-1"
        );
        assert!(hub.drive_shared_flows(now) >= 1, "the take");
        let given = gives(&mut rx);
        assert_eq!(
            given
                .iter()
                .map(|d| (d.task_id.as_str(), d.agent_id.as_str()))
                .collect::<Vec<_>>(),
            [("t-2", "dev")],
            "given to the idle developer"
        );
        // ADR-0185 step 08: an ordinary flow's give is as it was: the same dispatch, by the flow, carrying the flow's digest and slot and the
        // team's version, bound to a reference, and no specialist word anywhere in it.
        let (d, team_version) = (&given[0], hub.boards.team("p").version());
        assert_eq!(
            (
                d.project_id.as_str(),
                d.by_user.as_str(),
                d.flow_give.as_ref().map(|f| (
                    f.flow_sha256.clone(),
                    f.slot.as_str(),
                    f.team_version
                )),
                d.dispatch_ref.is_empty(),
                d.leader_give.is_none(),
            ),
            (
                "p",
                "flow:triage",
                Some((sha.clone(), "developer", team_version)),
                false,
                true
            )
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // S3d-3b-2: the developer's route has its plan limit nearly used. The task is taken and not given, and the leader is told
        // once; a newer reading with room gives it.
        let (hub, _link, mut rx, dir) = open(
            "spent",
            vec![
                "task.dispatch".to_string(),
                agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
                agora_protocol::handshake::QUOTA_ROUTES_V1.to_string(),
            ],
        );
        crate::project_quota::save(
            hub.store(),
            &v::ProjectQuotaSettings {
                project_id: "p".into(),
                share: true,
                routes: vec!["n2/shell".into()],
                ..Default::default()
            },
        )
        .unwrap();
        let routes = agora_protocol::handshake::QUOTA_ROUTES_V1;
        let quota_support = Support {
            generations: vec![1],
            capabilities: vec![routes.into()],
            required: vec![],
        };
        let mut session = NodeSession::new(hub.store(), "n2", &quota_support);
        session
            .hello(
                &Hello {
                    capabilities: vec![routes.into()],
                    ..hello()
                },
                0,
            )
            .unwrap();
        session.resume(&Resume::default()).unwrap();
        let reading = |seq: u64, level: &str, at: u64| {
            Event {
                producer_id: "n2".into(),
                seq,
                at_ms: at,
                body: Some(Body::QuotaRouteObserved(v::QuotaRouteObserved {
                    kind: "shell".into(),
                    window: "five_hour".into(),
                    level: level.into(),
                    resets_at_ms: now + 3_600_000,
                    observed_at_ms: at,
                    attribution: "default_login".into(),
                    source: "statusline".into(),
                    ..Default::default()
                })),
            }
            .encode_to_vec()
        };
        // What the machine was sent since the last look: the gives, and the flow's posts.
        let sent = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
            let (mut given, mut posts) = (0, Vec::new());
            while let Ok(item) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = item {
                    match request.command {
                        Some(Cmd::TaskDispatch(_)) => given += 1,
                        Some(Cmd::MeshPost(p)) => posts.push(p),
                        _ => {}
                    }
                }
            }
            (given, posts)
        };
        let _ = sent(&mut rx);
        hub.ingest(&mut session, &reading(5, "critical", real))
            .unwrap();
        // t-6571: a notice no post took is not used up. The machine's link is down at the first look (its receiver is gone), so the
        // leader is told at the look a minute later, on the link it has again.
        drop(rx);
        assert_eq!(hub.drive_shared_flows(now), 1, "the take");
        let (_back, mut rx) = hub.router().register_with_capabilities(
            "n2",
            vec![
                "task.dispatch".to_string(),
                agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
                agora_protocol::handshake::QUOTA_ROUTES_V1.to_string(),
            ],
        );
        assert_eq!(hub.drive_shared_flows(now + 1_000), 0);
        assert_eq!(sent(&mut rx), (0, Vec::new()), "tried again a minute later");
        let later = now + 61_000;
        assert_eq!(hub.drive_shared_flows(later), 0);
        let (given, posts) = sent(&mut rx);
        assert_eq!(given, 0, "not given on a spent route");
        assert_eq!(
            posts
                .iter()
                .map(|p| (
                    p.to.as_str(),
                    p.body.contains("plan limit") && p.body.contains("t-1")
                ))
                .collect::<Vec<_>>(),
            [("lead", true)],
            "the leader is told"
        );
        assert_eq!(hub.drive_shared_flows(later + 1_000), 0);
        assert_eq!(sent(&mut rx), (0, Vec::new()), "told once");
        // t-6571 (t-6451's follow-up): the developer stops, so the give waits for an agent, and starts again on its spent route. The
        // leader was told of this task already, so it is not told again.
        let exited = Event {
            producer_id: "n2".into(),
            seq: 6,
            at_ms: 6,
            body: Some(Body::AgentExited(v::AgentExited {
                agent_id: "dev".into(),
                exit_code: 0,
                ..Default::default()
            })),
        };
        hub.ingest(&mut session, &exited.encode_to_vec()).unwrap();
        assert_eq!(hub.drive_shared_flows(later + 1_200), 0);
        let mut again = Event::decode(agent("n2", 7, "dev").as_slice()).unwrap();
        if let Some(Body::AgentStarted(a)) = &mut again.body {
            a.first_run_id = vec![3; 16];
            a.run_id = vec![5; 16];
        }
        hub.ingest(&mut session, &again.encode_to_vec()).unwrap();
        assert_eq!(hub.drive_shared_flows(later + 1_400), 0);
        assert_eq!(
            sent(&mut rx),
            (0, Vec::new()),
            "not told again when the developer came back"
        );
        hub.ingest(&mut session, &reading(8, "ok", real + 500))
            .unwrap();
        assert_eq!(hub.drive_shared_flows(later + 2_000), 0);
        assert_eq!(sent(&mut rx).0, 1, "given once the route has room");
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // No machine agreed on `flow.shared.v1`: the task is taken, and its give waits.
        let (hub, _link, mut rx, dir) = open("none", vec!["task.dispatch".to_string()]);
        assert_eq!(hub.drive_shared_flows(now), 1, "the take");
        assert_eq!(hub.drive_shared_flows(now + 1_000), 0);
        assert!(gives(&mut rx).is_empty());
        // Nor does the router carry one there.
        let carried = hub.router().send(
            "n2",
            v::CommandRequest {
                command: Some(Cmd::TaskDispatch(v::TaskDispatch {
                    project_id: "p".into(),
                    task_id: "t-1".into(),
                    agent_id: "dev".into(),
                    flow_give: Some(v::FlowGive::default()),
                    ..Default::default()
                })),
                ..Default::default()
            },
        );
        assert_eq!(
            carried.err().map(|e| e.code),
            Some(agora_protocol::ErrorCode::ProtocolCapabilityMissing)
        );
        // Nor a check (S3d-4b).
        let checked = hub.router().send(
            "n2",
            v::CommandRequest {
                command: Some(Cmd::FlowCheckRun(v::FlowCheckRun::default())),
                ..Default::default()
            },
        );
        assert_eq!(
            checked.err().map(|e| e.code),
            Some(agora_protocol::ErrorCode::ProtocolCapabilityMissing)
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        let shared = vec![
            "task.dispatch".to_string(),
            agora_protocol::handshake::FLOW_SHARED_V1.to_string(),
        ];
        // A machine that takes it: the give goes to the developer, and nothing more goes until it is answered.
        let (hub, _link, mut rx, dir) = open("taken", shared.clone());
        assert_eq!(hub.drive_shared_flows(now), 1);
        let sent = gives(&mut rx);
        assert_eq!(sent.len(), 1);
        let d = &sent[0];
        assert_eq!(
            (d.task_id.as_str(), d.agent_id.as_str(), d.by_user.as_str()),
            ("t-1", "dev", "flow:triage")
        );
        assert_eq!(
            d.flow_give,
            Some(v::FlowGive {
                flow_sha256: sha.clone(),
                slot: "developer".into(),
                team_version: 3,
            })
        );
        assert_eq!(d.dispatch_ref.len(), crate::dispatch_ref::REF_LEN);
        assert_eq!(hub.drive_shared_flows(now + 1_000), 0);
        assert!(gives(&mut rx).is_empty(), "one give in flight");
        let before = hub.boards.flow("p").unwrap().1.run;
        assert!(ok(&claim(&hub, d)), "the machine's claim");
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Claimed
        );
        let after = hub.boards.flow("p").unwrap().1.run;
        assert_eq!(after.given_agent.as_deref(), Some("n2/dev"));
        assert_ne!(after, before);
        assert_eq!(
            given_steps(&hub).last().map(String::as_str),
            Some("give · given · went back 0")
        );
        hub.flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Done, now);
        assert!(
            matches!(
                hub.boards.flow("p").unwrap().1.run.run.map(|r| r.phase),
                Some(agora_core::flow_run::Phase::Given { claim_revision, .. }) if claim_revision > 0
            ),
            "the claim's revision in the run"
        );
        // Held by its agent: the run waits for the report, and gives nothing more.
        assert_eq!(hub.drive_shared_flows(now + 2_000), 1);
        assert_eq!(
            given_steps(&hub),
            [
                "take · taken · went back 0",
                "give · given · went back 0",
                "give · held · went back 0"
            ]
        );
        assert_eq!(hub.drive_shared_flows(now + 3_000), 0);
        assert!(gives(&mut rx).is_empty());
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // The flow stopped while the give was on its way: the claim moves nothing.
        let (hub, _link, mut rx, dir) = open("stopped", shared.clone());
        assert_eq!(hub.drive_shared_flows(now), 1);
        let d = gives(&mut rx).remove(0);
        let stop = v::CommandRequest {
            command: Some(Cmd::FlowStop(v::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha.clone(),
                ..Default::default()
            })),
            ..Default::default()
        };
        hub.shared_flow_command(&stop, "owner", now)
            .unwrap()
            .unwrap();
        let refused = claim(&hub, &d);
        assert!(!ok(&refused));
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Open
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // t-6653: the owner's Stop of that task's run while its give is on the way: the flow stays enabled, the claim moves nothing,
        // the step is in the task's history, and the next take passes over the card. A task the flow does not hold stops nothing.
        let (hub, _link, mut rx, dir) = open("stopped-task", shared.clone());
        assert_eq!(hub.drive_shared_flows(now), 1);
        let d = gives(&mut rx).remove(0);
        let stop_task = |task: &str| v::CommandRequest {
            command: Some(Cmd::FlowStop(v::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha.clone(),
                task_id: task.into(),
            })),
            ..Default::default()
        };
        assert_eq!(
            hub.shared_flow_command(&stop_task("t-9"), "owner", now)
                .unwrap()
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::FlowNotEnabled
        );
        let info = hub
            .shared_flow_command(&stop_task("t-1"), "owner", now)
            .unwrap()
            .unwrap();
        assert_eq!(info.state, v::FlowState::Enabled as i32, "the flow goes on");
        let run = hub.boards.flow("p").unwrap().1.run;
        assert_eq!(
            (run.task, run.run, run.stopped),
            (None, None, vec!["t-1".to_string()])
        );
        assert!(!ok(&claim(&hub, &d)), "the give's claim moves nothing");
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Open
        );
        assert!(
            given_steps(&hub)
                .last()
                .is_some_and(|s| s.ends_with(" · stopped · went back 0")),
            "{:?}",
            given_steps(&hub)
        );
        assert_eq!(
            hub.drive_shared_flows(now + 1_000),
            0,
            "nothing else to take"
        );
        assert!(gives(&mut rx).is_empty());
        assert!(hub.boards.flow("p").unwrap().1.run.task.is_none());
        // t-15828: only the person's To do gives it back to the flow: not another edit, nor a refused one.
        let edit = |title: Option<&str>, stage: Option<v::TaskStage>| {
            let edit = v::BoardEdit {
                project_id: "p".into(),
                edit: Some(v::board_edit::Edit::Change(v::BoardTaskChange {
                    task_id: "t-1".into(),
                    title: title.map(str::to_string),
                    stage: stage.map(|s| s as i32),
                    ..Default::default()
                })),
            };
            hub.board_edit("owner", edit, now + 1_500)
        };
        edit(Some("other words"), None).unwrap();
        edit(None, Some(v::TaskStage::Unspecified)).unwrap();
        edit(Some(" "), Some(v::TaskStage::Todo)).unwrap_err();
        let run = hub.boards.flow("p").unwrap().1.run;
        assert_eq!(run.stopped, ["t-1"]);
        to_do(&hub, "t-1", now + 1_800);
        let run = hub.boards.flow("p").unwrap().1.run;
        assert!(run.stopped.is_empty());
        hub.drive_shared_flows(now + 2_000);
        let run = hub.boards.flow("p").unwrap().1.run;
        assert_eq!(run.task.as_deref(), Some("t-1"), "a new run of it");
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // S3d-4b: once the developer reported the task, the check is stored as sent and goes to its machine; its answer, taken once,
        // moves the run on with the check's history. A refusal pauses the run (refused), a lost answer and a hub restart pause it as lost.
        let reported_with = |tag: &str, caps: Vec<String>| {
            let (hub, link, mut rx, dir) = open(tag, caps);
            assert_eq!(hub.drive_shared_flows(now), 1);
            let d = gives(&mut rx).remove(0);
            let before = hub.boards.flow("p").unwrap().1.run;
            assert!(ok(&claim(&hub, &d)));
            hub.flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Done, now);
            assert_eq!(hub.drive_shared_flows(now + 1_000), 1, "held");
            let mut report = call(
                "dev",
                "task_complete",
                r#"{"task_id":"t-1","summary":"done"}"#,
            );
            report.from_run_id = vec![4; 16];
            assert!(ok(&hub.board_call("n2", &report, now + 1_500)), "reported");
            assert_eq!(
                hub.drive_shared_flows(now + 2_000),
                1,
                "the check written as sent"
            );
            let mut checks = Vec::new();
            while let Ok(item) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = item {
                    if let Some(Cmd::FlowCheckRun(c)) = request.command {
                        checks.push(c);
                    }
                }
            }
            assert_eq!(checks.len(), 1, "sent once");
            (hub, link, rx, dir, checks.remove(0))
        };
        let reported = |tag: &str| reported_with(tag, shared.clone());
        let sent_phase = |hub: &Hub| {
            matches!(
                hub.boards.flow("p").unwrap().1.run.run.map(|r| r.phase),
                Some(agora_core::flow_run::Phase::CheckSent { .. })
            )
        };
        let result = |run_id: &[u8], outcome: bool| v::CommandResponse {
            result: Some(v::command_response::Result::Ok(v::CommandOk {
                result: Some(v::command_ok::Result::FlowCheckResult(v::FlowCheckResult {
                    run_id: run_id.to_vec(),
                    outcome,
                    output_tail: "x".repeat(5_000),
                    ..Default::default()
                })),
            })),
            ..Default::default()
        };
        let (hub, _link, mut rx, dir, c) = reported("checked");
        assert_eq!(
            (
                c.project_id.as_str(),
                c.task_id.as_str(),
                c.agent_id.as_str(),
                c.step_id.as_str()
            ),
            ("p", "t-1", "dev", "tests")
        );
        assert_eq!(c.flow_sha256, sha);
        assert_eq!(
            c.statement.as_ref().map(|s| s.flow_sha256.clone()),
            Some(sha.clone())
        );
        let run_id: [u8; 16] = c.run_id.clone().try_into().unwrap();
        assert!(sent_phase(&hub));
        assert_eq!(
            hub.drive_shared_flows(now + 3_000),
            0,
            "waits for its answer"
        );
        assert!(rx.try_recv().is_err(), "never sent again by itself");
        // Not this check's answer: dropped.
        let other = [9u8; 16];
        hub.flow_check_answered(
            "p",
            other,
            crate::hub::checked_of(Some(&result(&other, true)), &other),
            now + 3_500,
        );
        assert!(sent_phase(&hub));
        assert_eq!(
            crate::hub::checked_of(Some(&result(&other, true)), &run_id),
            agora_mesh::flow_drive::Checked::Refused(None),
            "another check's result in the answer"
        );
        let Some(agora_mesh::flow_drive::Checked::Ran { tail, .. }) = Some(crate::hub::checked_of(
            Some(&result(&run_id, true)),
            &run_id,
        )) else {
            panic!("not ran");
        };
        assert_eq!(
            tail.map(|t| t.len()),
            Some(4096),
            "the tail kept at most 4 KiB"
        );
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(Some(&result(&run_id, true)), &run_id),
            now + 4_000,
        );
        assert!(!sent_phase(&hub));
        assert_eq!(paused(&hub), None);
        assert_eq!(
            given_steps(&hub).last().map(String::as_str),
            Some("tests · passed · went back 0")
        );
        let written = hub.boards.flow("p").unwrap().1.run;
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(Some(&result(&run_id, false)), &run_id),
            now + 5_000,
        );
        assert_eq!(hub.boards.flow("p").unwrap().1.run, written, "taken once");
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        let (hub, _link, mut rx, dir, c) = reported("check-back-edge");
        let run_id: [u8; 16] = c.run_id.try_into().unwrap();
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(Some(&result(&run_id, false)), &run_id),
            now + 4_000,
        );
        hub.drive_shared_flows(now + 4_000);
        let retry = gives(&mut rx);
        assert_eq!(retry.len(), 1, "the failed check gives the same card again");
        assert_eq!(retry[0].task_id, "t-1");
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Done
        );
        assert!(ok(&claim(&hub, &retry[0])));
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Claimed
        );
        assert!(hub
            .store()
            .events_after(0, 10_000)
            .unwrap()
            .iter()
            .any(|row| matches!(
                Event::decode(row.payload.as_slice()).unwrap().body,
                Some(Body::TaskHistoryRecorded(h)) if h.task_id == "t-1"
                    && h.entry.as_ref().is_some_and(|e| e.kind() == v::TaskHistoryKind::Reopened
                        && e.actor_agent_id == "flow:triage")
            )));
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        let (hub, _link, mut rx, dir, c) = reported("check-refused");
        let run_id: [u8; 16] = c.run_id.clone().try_into().unwrap();
        let refusal = v::CommandResponse {
            result: Some(v::command_response::Result::Err(
                agora_protocol::Error::new(agora_protocol::ErrorCode::FlowCheckRefused)
                    .with("reason", "confinement")
                    .to_info(),
            )),
            ..Default::default()
        };
        // t-15677: a check that began there and has no outcome is lost, not refused.
        let lost = v::CommandResponse {
            result: Some(v::command_response::Result::Err(
                agora_protocol::Error::new(agora_protocol::ErrorCode::FlowCheckRefused)
                    .with("reason", "lost")
                    .to_info(),
            )),
            ..Default::default()
        };
        assert_eq!(
            crate::hub::checked_of(Some(&lost), &run_id),
            agora_mesh::flow_drive::Checked::Lost
        );
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(Some(&refusal), &run_id),
            now + 4_000,
        );
        assert_eq!(paused(&hub), Some(agora_core::flow_run::Pause::Refused));
        assert!(!sent_phase(&hub), "back at the check's step");
        // Amendment E decision 6: the shared card says the machine's reason.
        assert_eq!(
            hub.boards.flow_runs_now("p")["t-1"].paused_why,
            "confinement"
        );
        // The owner enables the same flow again: the check is sent again, once.
        hub.shared_flow_command(&enable(3), "owner", now + 4_500)
            .unwrap()
            .unwrap();
        assert_eq!(paused(&hub), None);
        assert_eq!(hub.drive_shared_flows(now + 5_000), 1);
        let again = std::iter::from_fn(|| rx.try_recv().ok())
            .filter(|item| {
                matches!(item, crate::router::ToNode::Command { request, .. }
                    if matches!(request.command, Some(Cmd::FlowCheckRun(_))))
            })
            .count();
        assert_eq!(again, 1, "the check sent again");
        assert!(sent_phase(&hub));
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // The hub started again on the same store still says the machine's reason.
        let (hub, link, _rx, dir, c) = reported("check-refused-restart");
        let run_id: [u8; 16] = c.run_id.clone().try_into().unwrap();
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(Some(&refusal), &run_id),
            now + 4_000,
        );
        drop((link, hub));
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        assert_eq!(hub.load_enabled_flow_boards(now + 5_000), 1);
        assert_eq!(paused(&hub), Some(agora_core::flow_run::Pause::Refused));
        assert_eq!(
            hub.boards.flow_runs_now("p")["t-1"].paused_why,
            "confinement"
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        let (hub, _link, _rx, dir, c) = reported("check-lost");
        let run_id: [u8; 16] = c.run_id.clone().try_into().unwrap();
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(None, &run_id),
            now + 4_000,
        );
        assert_eq!(paused(&hub), Some(agora_core::flow_run::Pause::CheckLost));
        assert_eq!(
            hub.drive_shared_flows(now + 5_000),
            0,
            "never sent again by itself"
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // t-6451 F2670 (flows.md, ADR-0169 decision 7): the owner's Stop while a check is out ends it, and its answer is dropped. The
        // same flow enabled again sends the check again, with a new id, and the ended check's late answer is not taken (before, the
        // run waited for good on the ended check).
        let (hub, _link, mut rx, dir, c) = reported("stop-check");
        let ended: [u8; 16] = c.run_id.clone().try_into().unwrap();
        let stop = v::CommandRequest {
            command: Some(Cmd::FlowStop(v::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha.clone(),
                ..Default::default()
            })),
            ..Default::default()
        };
        hub.shared_flow_command(&stop, "owner", now + 3_000)
            .unwrap()
            .unwrap();
        hub.flow_check_answered(
            "p",
            ended,
            crate::hub::checked_of(None, &ended),
            now + 4_000,
        );
        hub.shared_flow_command(&enable(3), "owner", now + 4_500)
            .unwrap()
            .unwrap();
        assert_eq!(paused(&hub), None);
        assert_eq!(hub.drive_shared_flows(now + 5_000), 1);
        let again: Vec<v::FlowCheckRun> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|item| match item {
                crate::router::ToNode::Command { request, .. } => match request.command {
                    Some(Cmd::FlowCheckRun(c)) => Some(c),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(again.len(), 1, "the check sent again, once");
        assert_ne!(again[0].run_id, ended.to_vec(), "with a new id");
        hub.flow_check_answered(
            "p",
            ended,
            crate::hub::checked_of(Some(&result(&ended, true)), &ended),
            now + 5_500,
        );
        assert!(
            sent_phase(&hub),
            "the ended check's late answer is not taken"
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // ADR-0191 (t-11005): a check no run waits on any more is ended on its machine, once, and only on one that agreed
        // `flow.check_end.v1`: after the owner's Stop, a pause and a lost answer; never while the run waits on it, nor once answered.
        let ends = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
            std::iter::from_fn(|| rx.try_recv().ok())
                .filter_map(|item| match item {
                    crate::router::ToNode::Command { request, .. } => match request.command {
                        Some(Cmd::FlowCheckEnd(e)) => Some(e),
                        _ => None,
                    },
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut end_caps = shared.clone();
        end_caps.push(agora_protocol::handshake::FLOW_CHECK_END_V1.to_string());
        let (hub, _link, mut rx, dir, c) = reported_with("end-stopped", end_caps.clone());
        assert_eq!(
            hub.end_unwaited_checks(now + 2_500),
            0,
            "the run waits on it"
        );
        hub.shared_flow_command(&stop, "owner", now + 3_000)
            .unwrap()
            .unwrap();
        assert_eq!(
            hub.end_unwaited_checks(now + 3_000),
            1,
            "stopped: ended there"
        );
        let sent = ends(&mut rx);
        assert_eq!(sent.len(), 1);
        assert_eq!(
            (
                sent[0].project_id.as_str(),
                &sent[0].flow_sha256,
                &sent[0].run_id
            ),
            ("p", &sha, &c.run_id)
        );
        assert_eq!(hub.end_unwaited_checks(now + 3_500), 0, "ended once");
        assert!(ends(&mut rx).is_empty());
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // ADR-0169 Amendment D (t-11088 b3b, agent-249's read): the flow put in another's place while the replaced one is mid-run. Its
        // give on its way is forgotten (its claim moves nothing and the card stays on the board) and a check it has out is ended there;
        // no run holds its card any more.
        let mut many_caps = end_caps.clone();
        many_caps.push(agora_protocol::handshake::FLOW_MANY_V1.to_string());
        let replace = |hub: &Hub| {
            let other = b"format = 1\nname = \"other\"\nslots = []\n\n\
                [[steps]]\nid = \"take\"\nkind = \"take\"\nlabel = \"other\"\nnext = \"hold\"\n\n\
                [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
                .to_vec();
            let version = hub.boards.team("p").version();
            let mut s = v::FlowStatement {
                project_id: "p".into(),
                name: "other".into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &other)
                    .as_ref()
                    .to_vec(),
                flow: other,
                team_version: version + 1,
                issued_at_ms: real,
                expires_at_ms: real + 30 * 60 * 1000,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: "d1".into(),
                replaces_flow_sha256: sha.clone(),
                ..Default::default()
            };
            s.signature = key.sign(&agora_protocol::flow::message_v2_of(&s));
            hub.shared_flow_command(
                &v::CommandRequest {
                    command: Some(Cmd::FlowEnable(v::FlowEnable {
                        expected_team_version: version,
                        statement: Some(s),
                    })),
                    ..Default::default()
                },
                "owner",
                now + 3_000,
            )
            .unwrap()
            .unwrap();
            assert!(hub
                .boards
                .flow_by("p", &<[u8; 32]>::try_from(sha.as_slice()).unwrap())
                .is_none());
        };
        let (hub, _link, mut rx, dir) = open("replaced-give", many_caps.clone());
        assert_eq!(hub.drive_shared_flows(now), 1);
        let d = gives(&mut rx).remove(0);
        assert_eq!(hub.gives_on_the_way("p").len(), 1);
        replace(&hub);
        assert!(hub.gives_on_the_way("p").is_empty(), "the give forgotten");
        assert!(!ok(&claim(&hub, &d)), "its claim moves nothing");
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Open
        );
        assert!(hub.boards.flow_runs_now("p").is_empty(), "no run holds it");
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);
        let (hub, _link, mut rx, dir, c) = reported_with("replaced-check", many_caps.clone());
        assert_eq!(
            hub.end_unwaited_checks(now + 2_500),
            0,
            "the run waits on it"
        );
        replace(&hub);
        assert_eq!(
            hub.end_unwaited_checks(now + 3_000),
            1,
            "replaced: ended there"
        );
        assert_eq!(
            ends(&mut rx)
                .iter()
                .map(|e| (e.flow_sha256.clone(), e.run_id.clone()))
                .collect::<Vec<_>>(),
            [(sha.clone(), c.run_id.clone())]
        );
        assert!(hub.boards.flow_runs_now("p").is_empty(), "no run holds it");
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // ADR-0169 Amendment D (t-11088 b3b, agent-249's read): a machine that was offline when a flow was added beside the others,
        // back without `flow.many.v1`, knows only the flow enabled last (as the relay gives it): that flow gives there, the other's give
        // waits, and goes once the machine agreed `flow.many.v1`.
        let (hub, link, mut rx, dir) = open("older-many", shared.clone());
        let _ = hub.board_call(
            "n2",
            &call(
                "lead",
                "task_create",
                r#"{"title":"Focus","labels":["ux"]}"#,
            ),
            now,
        );
        all_to_do(&hub, now);
        let ux = b"format = 1\nname = \"ux\"\nslots = [\"developer\"]\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nlabel = \"ux\"\nnext = \"give\"\n\n\
            [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"hold\"\n\n\
            [[steps]]\nid = \"hold\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n"
            .to_vec();
        let ux_sha: [u8; 32] = ring::digest::digest(&ring::digest::SHA256, &ux)
            .as_ref()
            .try_into()
            .unwrap();
        let version = hub.boards.team("p").version();
        let mut added = v::FlowStatement {
            project_id: "p".into(),
            name: "ux".into(),
            flow_sha256: ux_sha.to_vec(),
            flow: ux,
            bindings: vec![v::FlowRoleBinding {
                slot: "developer".into(),
                to: Some(v::flow_role_binding::To::Role(
                    v::TeamRole::Developer as i32,
                )),
            }],
            team_version: version + 1,
            issued_at_ms: real,
            expires_at_ms: real + 30 * 60 * 1000,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        added.signature = key.sign(&agora_protocol::flow::message_v2_of(&added));
        let kept = crate::board::teams::flow_from_statement(&prost::Message::encode_to_vec(&added))
            .unwrap();
        hub.boards
            .change_team("p", |t| {
                t.apply(
                    version,
                    &agora_core::team::TeamChange::FlowAdd {
                        flow: kept,
                        ended: Vec::new(),
                    },
                )
            })
            .unwrap();
        hub.boards.set_flow(
            "p",
            Some(crate::board::teams::HubFlow {
                run: agora_mesh::flow_drive::FlowRuntime::enabled(ux_sha),
                by: "owner".into(),
            }),
        );
        // The log says it too, as the enable does: a hub that starts again compares the two (t-15684).
        hub.emit_for_test(
            Body::FlowChanged(v::FlowChanged {
                project_id: "p".into(),
                flow_sha256: ux_sha.to_vec(),
                state: v::FlowState::Enabled as i32,
                ..Default::default()
            }),
            now,
        )
        .unwrap();
        let _ = hub.drive_shared_flows(now);
        assert_eq!(
            gives(&mut rx)
                .iter()
                .map(|d| d.task_id.as_str())
                .collect::<Vec<_>>(),
            ["t-2"],
            "only the flow enabled last gives there"
        );
        drop((link, rx));
        let mut caps = shared.clone();
        caps.push(agora_protocol::handshake::FLOW_MANY_V1.to_string());
        let (_link, mut rx) = hub.router().register_with_capabilities("n2", caps);
        let _ = hub.drive_shared_flows(now + 1_000);
        assert_eq!(
            gives(&mut rx)
                .iter()
                .map(|d| d.task_id.as_str())
                .collect::<Vec<_>>(),
            ["t-1"],
            "the other once the machine agreed flow.many.v1"
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // A pause with the check out (as `pause_pinned` leaves the run: paused, the check still marked sent) ends it; the owner's resume
        // sends the check again with a new id, which the run waits on, so that one is not ended.
        let (hub, _link, mut rx, dir, c) = reported_with("end-paused", end_caps.clone());
        let mut flow = hub.boards.flow("p").unwrap().1;
        flow.run.run.as_mut().unwrap().paused = Some(agora_core::flow_run::Pause::Refused);
        hub.boards.set_flow("p", Some(flow));
        assert!(sent_phase(&hub), "still marked sent");
        assert_eq!(
            hub.end_unwaited_checks(now + 3_000),
            1,
            "paused: ended there"
        );
        assert_eq!(ends(&mut rx)[0].run_id, c.run_id);
        hub.shared_flow_command(&enable(3), "owner", now + 3_500)
            .unwrap()
            .unwrap();
        assert_eq!(hub.drive_shared_flows(now + 4_000), 1);
        let again: Vec<v::FlowCheckRun> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|item| match item {
                crate::router::ToNode::Command { request, .. } => match request.command {
                    Some(Cmd::FlowCheckRun(c)) => Some(c),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(again.len(), 1, "resumed: the check sent again");
        assert_ne!(again[0].run_id, c.run_id, "with a new id");
        assert_eq!(
            hub.end_unwaited_checks(now + 4_500),
            0,
            "the new one is waited on"
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        let (hub, _link, mut rx, dir, c) = reported_with("end-lost", end_caps.clone());
        let run_id: [u8; 16] = c.run_id.clone().try_into().unwrap();
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(None, &run_id),
            now + 4_000,
        );
        assert_eq!(paused(&hub), Some(agora_core::flow_run::Pause::CheckLost));
        assert_eq!(
            hub.end_unwaited_checks(now + 4_000),
            1,
            "counted lost: ended there"
        );
        assert_eq!(ends(&mut rx).len(), 1);
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // Lost with its link: kept while the machine is away and within the hub's wait, ended once it is back; past the wait, forgotten.
        let (hub, link, _rx, dir, c) = reported_with("end-away", end_caps.clone());
        let run_id: [u8; 16] = c.run_id.clone().try_into().unwrap();
        drop(link);
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(None, &run_id),
            now + 4_000,
        );
        assert_eq!(hub.end_unwaited_checks(now + 4_000), 0, "away: kept");
        let (_back, mut rx) = hub
            .router()
            .register_with_capabilities("n2", end_caps.clone());
        assert_eq!(hub.end_unwaited_checks(now + 5_000), 1, "back: ended there");
        assert_eq!(ends(&mut rx)[0].run_id, c.run_id);
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);
        let (hub, link, _rx, dir, c) = reported_with("end-away-past", end_caps.clone());
        let run_id: [u8; 16] = c.run_id.clone().try_into().unwrap();
        drop(link);
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(None, &run_id),
            now + 4_000,
        );
        assert_eq!(hub.end_unwaited_checks(now + 4_000), 0, "away: kept");
        assert_eq!(
            hub.end_unwaited_checks(now + 10_000_000),
            0,
            "past the wait: forgotten"
        );
        let (_back, mut rx) = hub
            .router()
            .register_with_capabilities("n2", end_caps.clone());
        assert_eq!(hub.end_unwaited_checks(now + 10_000_500), 0);
        assert!(ends(&mut rx).is_empty());
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        let (hub, _link, mut rx, dir, c) = reported_with("end-answered", end_caps.clone());
        let run_id: [u8; 16] = c.run_id.clone().try_into().unwrap();
        hub.check_came_back(&run_id);
        hub.flow_check_answered(
            "p",
            run_id,
            crate::hub::checked_of(Some(&result(&run_id, true)), &run_id),
            now + 4_000,
        );
        assert!(!sent_phase(&hub));
        assert_eq!(
            hub.end_unwaited_checks(now + 4_000),
            0,
            "answered: nothing runs there"
        );
        assert!(ends(&mut rx).is_empty());
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // A machine that did not agree the word is never sent one: its check runs to its end, its answer dropped, as before.
        let (hub, _link, mut rx, dir, _c) = reported("end-older");
        hub.shared_flow_command(&stop, "owner", now + 3_000)
            .unwrap()
            .unwrap();
        assert_eq!(hub.end_unwaited_checks(now + 3_000), 0);
        assert!(ends(&mut rx).is_empty());
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // t-6451 F2671 (ADR-0169 Amendment A): a card the flow is about to give is not taken by automatic pickup (ADR-0131) either,
        // though it is marked for it; the flow's own give still claims it.
        let mut caps = shared.clone();
        caps.push(agora_protocol::handshake::BOARD_TAKE_NEXT_V1.to_string());
        let (hub, _link, mut rx, dir) = open("pickup", caps);
        hub.task_pickup_set(&v::TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: true,
            node_ids: vec!["n2".into()],
            agent_kinds: vec!["shell".into()],
        })
        .unwrap();
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(now).unwrap();
        hub.task_pickup_eligible_set(
            &v::TaskPickupEligibleSet {
                project_id: "p".into(),
                task_id: "t-1".into(),
                eligible: true,
            },
            now,
        )
        .unwrap();
        assert_eq!(hub.drive_shared_flows(now), 1);
        let d = gives(&mut rx).remove(0);
        let mut take = call("dev", "task_take_next", "{}");
        take.from_run_id = vec![4; 16];
        take.request_seq = 1;
        let took = hub.board_call("n2", &take, now + 1_000);
        let crate::board::Verdict::Done { result, .. } = &took.verdict else {
            panic!("{:?}", took.verdict);
        };
        assert!(
            result.to_string().contains(r#"\"outcome\":\"empty\""#),
            "{result}"
        );
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Open
        );
        assert!(ok(&claim(&hub, &d)), "the flow's give claims it");
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Claimed
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        let (hub, _link, _rx, dir, _) = reported("check-restart");
        drop(hub);
        let again = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let _ = again.board_call("n2", &call("lead", "task_list", "{}"), now);
        assert_eq!(
            paused(&again),
            Some(agora_core::flow_run::Pause::CheckLost),
            "a check out at a restart is lost, never sent again"
        );
        drop(again);
        let _ = std::fs::remove_dir_all(dir);

        // S3b-3: a hub restart while a give is on its way loses its reference. The machine's claim with it is refused, as is an agent's
        // own claim of the card, and the card stays the flow's: given again with a new reference, whose claim stores the run.
        let (hub, _link, mut rx, dir) = open("restart", shared.clone());
        assert_eq!(hub.drive_shared_flows(now), 1);
        let lost = gives(&mut rx).remove(0);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let (_link, mut rx) = hub
            .router()
            .register_with_capabilities("n2", shared.clone());
        // The machines say they are up again, their event numbers going on.
        for (node, base) in [("n1", 3u64), ("n2", 5u64)] {
            let mut session = open_session(&hub, &support, node);
            hub.ingest(&mut session, &online(node, base)).unwrap();
            let seen = Event {
                producer_id: node.into(),
                seq: base + 1,
                at_ms: base + 1,
                body: Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: format!("c-{node}"),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                })),
            };
            hub.ingest(&mut session, &seen.encode_to_vec()).unwrap();
            if node == "n2" {
                for (seq, who, first, run) in [(base + 2, "lead", 1, 2), (base + 3, "dev", 3, 4)] {
                    let mut started = Event::decode(agent("n2", seq, who).as_slice()).unwrap();
                    if let Some(Body::AgentStarted(a)) = &mut started.body {
                        a.first_run_id = vec![first; 16];
                        a.run_id = vec![run; 16];
                    }
                    hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
                }
            }
        }
        let later = now + crate::board::JOIN_WAIT_MS + 1_000;
        let claim_at = |hub: &Hub, reference: &[u8]| {
            let mut c = call("dev", "task_claim", r#"{"task_id":"t-1"}"#);
            c.dispatch_ref = reference.to_vec();
            c.from_run_id = vec![4; 16];
            hub.board_call("n2", &c, later)
        };
        for (reference, who) in [
            (lost.dispatch_ref.as_slice(), "the lost reference"),
            (&[][..], "no reference"),
        ] {
            let crate::board::Verdict::Done {
                result,
                is_error: true,
            } = claim_at(&hub, reference).verdict
            else {
                panic!("{who}: not refused");
            };
            let said = result.to_string();
            assert!(
                said.contains("flow.not_enabled") && said.contains("giving"),
                "{who}: {said}"
            );
            assert_eq!(
                hub.boards.board_task("p", "t-1").unwrap().status,
                TaskStatus::Open,
                "{who}"
            );
        }
        assert_eq!(hub.drive_shared_flows(later + 1_000), 0);
        let again = gives(&mut rx);
        assert_eq!(again.len(), 1, "given again");
        assert_ne!(again[0].dispatch_ref, lost.dispatch_ref);
        assert!(ok(&claim_at(&hub, &again[0].dispatch_ref)));
        assert_eq!(
            hub.boards.board_task("p", "t-1").unwrap().status,
            TaskStatus::Claimed
        );
        assert_eq!(
            given_steps(&hub).last().map(String::as_str),
            Some("give · given · went back 0")
        );
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // ADR-0169 Amendment A (`TaskChanged.flow_run`): each hub change of the flow's card carries its run, and a run that moved with no
        // change of the card is stated again: a restatement that moves the run only, never the claim revision a checkpoint is held to.
        // A hub opened again states nothing again; a run of another version than the kept statement shows none.
        let (hub, _link, mut rx, dir) = open("cards", shared.clone());
        let changes = |hub: &Hub| -> Vec<Event> {
            hub.store()
                .events_after(0, 10_000)
                .unwrap()
                .iter()
                .map(|row| Event::decode(row.payload.as_slice()).unwrap())
                .filter(|e| matches!(&e.body, Some(Body::TaskChanged(c)) if c.task_id == "t-1"))
                .collect()
        };
        let shown = |e: &Event| match &e.body {
            Some(Body::TaskChanged(c)) => c.flow_run.as_ref().map(|r| (r.step_id.clone(), r.state)),
            _ => None,
        };
        let row = |hub: &Hub| hub.view().0.tasks["p/t-1"].clone();
        assert_eq!(hub.drive_shared_flows(now), 1);
        let d = gives(&mut rx).remove(0);
        assert_eq!(
            row(&hub)
                .flow_run
                .clone()
                .map(|r| (r.name, r.step_id, r.state)),
            Some((
                "triage".to_string(),
                "give".to_string(),
                v::TaskFlowRunState::Waiting as i32
            )),
            "the take stated, the give not claimed yet"
        );
        let before = hub.boards.flow("p").unwrap().1.run;
        assert!(ok(&claim(&hub, &d)));
        let claimed = changes(&hub).pop().unwrap();
        assert!(
            matches!(&claimed.body, Some(Body::TaskChanged(c)) if c.claimed_by_agent_id == "n2/dev"),
            "the claim"
        );
        assert_eq!(
            shown(&claimed),
            Some(("give".to_string(), v::TaskFlowRunState::Running as i32)),
            "the claim carries the run"
        );
        let revision = row(&hub).board_revision;
        let mut checkpoint = call(
            "dev",
            agora_mesh::mcp::TASK_CHECKPOINT_TOOL,
            r#"{"task_id":"t-1","summary":"Half done.","commits":["1111111111111111111111111111111111111111"]}"#,
        );
        checkpoint.from_run_id = vec![4; 16];
        let answered = hub.board_call("n2", &checkpoint, now + 500);
        assert!(ok(&answered), "{:?}", answered.verdict);
        assert!(row(&hub).checkpoint.is_some());
        hub.flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Done, now);
        let count = changes(&hub).len();
        assert_eq!(hub.drive_shared_flows(now + 1_000), 1, "held");
        let restated = changes(&hub);
        assert_eq!(restated.len(), count + 1, "the run's move stated once");
        assert_eq!(
            shown(restated.last().unwrap()),
            Some(("hold".to_string(), v::TaskFlowRunState::Waiting as i32))
        );
        let after = row(&hub);
        assert_eq!(
            (
                after.board_revision,
                after.owner.as_str(),
                after.checkpoint.is_some()
            ),
            (revision, "n2/dev", true),
            "the claim revision and the checkpoint stay"
        );
        assert_eq!(
            after.flow_run.clone().map(|r| r.step_id),
            Some("hold".to_string())
        );
        // A scoped window that holds the project gets the restatement whole; one that holds none of it gets no change of the card.
        let (view, _) = hub.view();
        let mut sees =
            crate::scope::Scope::from_view(["n2/p".into()].into(), &view).with_shared_boards();
        let mut blind =
            crate::scope::Scope::from_view(["n1/q".into()].into(), &view).with_shared_boards();
        let last = restated.last().unwrap();
        assert!(sees.admit(last));
        assert_eq!(
            sees.project_board_event(last).as_ref().and_then(shown),
            shown(last)
        );
        assert!(restated.iter().all(|e| !blind.admit(e)));
        // The owner stops the flow: the card stays the developer's, its run paused.
        let stop = v::CommandRequest {
            command: Some(Cmd::FlowStop(v::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha.clone(),
                ..Default::default()
            })),
            ..Default::default()
        };
        hub.shared_flow_command(&stop, "owner", now + 2_000)
            .unwrap()
            .unwrap();
        assert_eq!(
            row(&hub).flow_run.clone().map(|r| (r.step_id, r.state)),
            Some(("hold".to_string(), v::TaskFlowRunState::Paused as i32))
        );
        assert_eq!(row(&hub).board_revision, revision);
        let stopped = changes(&hub).len();
        drop(hub);
        // Opened again: the view is rebuilt from the log, so the board's next store states the card nothing again.
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let _ = hub.board_call("n2", &call("lead", "task_list", "{}"), now + 3_000);
        assert_eq!(
            hub.boards.flow_runs_now("p").len(),
            1,
            "the board and its run read"
        );
        let mut bodies = Vec::new();
        hub.state_flow_runs(&hub.lock(), "p", &mut bodies);
        assert!(bodies.is_empty(), "nothing stated again: {bodies:?}");
        assert_eq!(changes(&hub).len(), stopped);
        assert_eq!(
            row(&hub).flow_run.clone().map(|r| r.state),
            Some(v::TaskFlowRunState::Paused as i32)
        );
        // The run holding a card the hub's view has no row of: that card is never stated, and t-1, out of the run now, is restated
        // with no run.
        let kept = hub.boards.flow("p").unwrap().1;
        let mut ghost = kept.clone();
        ghost.run.task = Some("t-404".into());
        hub.boards.set_flow("p", Some(ghost));
        assert_eq!(hub.boards.flow_runs_now("p").len(), 1);
        let mut bodies = Vec::new();
        hub.state_flow_runs(&hub.lock(), "p", &mut bodies);
        assert_eq!(
            bodies
                .iter()
                .map(|b| match b {
                    Body::TaskChanged(c) => (c.task_id.as_str(), c.flow_run.is_some()),
                    _ => ("", true),
                })
                .collect::<Vec<_>>(),
            [("t-1", false)]
        );
        // A run of another flow than the kept statement's shows none (ADR-0169 Amendment D: a run is kept under its own flow's hash, so
        // the project's only run here is one of a flow not in force).
        let mut other = kept;
        other.run.sha256 = [9; 32];
        hub.boards
            .set_flows("p", std::collections::BTreeMap::from([([9; 32], other)]));
        assert!(hub.boards.flow_runs_now("p").is_empty());
        drop(hub);
        let _ = std::fs::remove_dir_all(dir);

        // A machine that refuses it: the run waits for the owner, refused, written once. One that cannot take it yet: given again later.
        let (hub, _link, mut rx, dir) = open("refused", shared);
        assert_eq!(hub.drive_shared_flows(now), 1);
        let d = gives(&mut rx).remove(0);
        let before = hub.boards.flow("p").unwrap().1.run;
        hub.flow_give_answered("p", &d.dispatch_ref, &before, GiveAnswer::Wait, now + 1_000);
        assert_eq!(
            hub.drive_shared_flows(now + 2_000),
            0,
            "waits before it gives again"
        );
        assert!(gives(&mut rx).is_empty());
        assert_eq!(hub.drive_shared_flows(now + 7_000), 0);
        let again = gives(&mut rx);
        assert_eq!(again.len(), 1, "given again");
        assert_ne!(again[0].dispatch_ref, d.dispatch_ref);
        hub.flow_give_answered(
            "p",
            &again[0].dispatch_ref,
            &before,
            GiveAnswer::Refused(agora_protocol::ErrorCode::FlowPolicyOff, "off".into()),
            now + 8_000,
        );
        assert_eq!(paused(&hub), Some(agora_core::flow_run::Pause::Refused));
        let written = hub.boards.flow("p").unwrap().1.run;
        hub.flow_give_answered(
            "p",
            &again[0].dispatch_ref,
            &before,
            GiveAnswer::Refused(agora_protocol::ErrorCode::FlowPolicyOff, "off".into()),
            now + 9_000,
        );
        assert_eq!(hub.drive_shared_flows(now + 10_000), 0);
        assert!(gives(&mut rx).is_empty(), "a paused run gives nothing");
        assert_eq!(hub.boards.flow("p").unwrap().1.run, written, "written once");
        drop(hub);
        // Stored: a hub opened again reads the run waiting, refused.
        let again = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let _ = again.board_call("n2", &call("lead", "task_list", "{}"), now);
        assert_eq!(paused(&again), Some(agora_core::flow_run::Pause::Refused));
        drop(again);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the hub relays the owner's own `FlowEnable` of a shared project's flow, and its
    /// `FlowStop`, to a machine of the project that agreed `flow.shared.v1`, each after that machine answered the team statement (at a
    /// change, and again at its Welcome); a machine without the capability gets the statement alone, and one that never answered gets no
    /// flow.
    /// t-6991 (first flow trial): a machine's refusal of a give says why (`policy`: `off`, or `skip_permissions` for an agent that acts
    /// without asking when the flow was not enabled for those), and the hub keeps that reason for its log line.
    #[test]
    fn a_refused_give_keeps_the_machines_reason() {
        use agora_protocol::v1;
        let refusal = |policy: Option<&str>| {
            let params = policy
                .map(|text| {
                    (
                        "policy".to_string(),
                        v1::ParamValue {
                            value: Some(v1::param_value::Value::Str(text.to_string())),
                        },
                    )
                })
                .into_iter()
                .collect();
            v1::CommandResponse {
                result: Some(v1::command_response::Result::Err(v1::ErrorInfo {
                    code: "flow.policy_off".into(),
                    params,
                })),
                ..Default::default()
            }
        };
        assert_eq!(
            GiveAnswer::of(Some(&refusal(Some("skip_permissions")))),
            GiveAnswer::Refused(
                agora_protocol::ErrorCode::FlowPolicyOff,
                "skip_permissions".into()
            )
        );
        assert_eq!(
            GiveAnswer::of(Some(&refusal(None))),
            GiveAnswer::Refused(agora_protocol::ErrorCode::FlowPolicyOff, String::new())
        );
    }

    /// t-6991: the hub's log says why a machine refused a flow's check: the code and its parameters.
    #[test]
    fn a_refused_check_is_said_with_its_code_and_parameters() {
        use agora_protocol::v1;
        let err = |code: &str, params: Vec<(&str, v1::param_value::Value)>| v1::CommandResponse {
            result: Some(v1::command_response::Result::Err(v1::ErrorInfo {
                code: code.into(),
                params: params
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v1::ParamValue { value: Some(v) }))
                    .collect(),
            })),
            ..Default::default()
        };
        let busy = err(
            "flow.policy_off",
            vec![("policy", v1::param_value::Value::Str("give".into()))],
        );
        assert_eq!(
            crate::hub::refusal_text(Some(&busy)).as_deref(),
            Some("flow.policy_off policy=give")
        );
        let many = err(
            "flow.budget_spent",
            vec![
                ("limit", v1::param_value::Value::Int(20)),
                ("checks", v1::param_value::Value::Str("per hour".into())),
            ],
        );
        assert_eq!(
            crate::hub::refusal_text(Some(&many)).as_deref(),
            Some("flow.budget_spent checks=per hour limit=20")
        );
        assert_eq!(crate::hub::refusal_text(None), None);
    }

    #[test]
    fn the_hub_relays_a_shared_flow_after_the_team_statement_to_the_machines_that_agreed() {
        use agora_protocol::handshake::{FLOW_SHARED_V1, TEAM_LEADER_GIVE_V1};
        use agora_protocol::v1 as v;
        use v::command_request::Command as Cmd;
        let dir = std::env::temp_dir().join(format!("hub-flow-relay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let key = crate::devices::tests::Key::new();
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let both = vec![TEAM_LEADER_GIVE_V1.to_string(), FLOW_SHARED_V1.to_string()];
        let (_l1, mut rx1) = hub.router().register_with_capabilities("n1", both);
        let (_l2, mut rx2) = hub
            .router()
            .register_with_capabilities("n2", vec![TEAM_LEADER_GIVE_V1.to_string()]);
        for node in ["n1", "n2"] {
            let mut session = open_session(&hub, &support, node);
            hub.ingest(&mut session, &online(node, 1)).unwrap();
            let checkout = Body::CheckoutDiscovered(v::CheckoutDiscovered {
                checkout_id: format!("c-{node}"),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            });
            let seen = Event {
                producer_id: node.into(),
                seq: 2,
                at_ms: 2,
                body: Some(checkout),
            };
            hub.ingest(&mut session, &seen.encode_to_vec()).unwrap();
            if node == "n2" {
                let mut started = Event::decode(agent("n2", 3, "lead").as_slice()).unwrap();
                if let Some(Body::AgentStarted(a)) = &mut started.body {
                    a.first_run_id = vec![1; 16];
                    a.run_id = vec![2; 16];
                }
                hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
            }
        }
        let list = v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: "task_list".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        let _ = hub.board_call("n2", &list, now);
        assert!(hub.boards.has("p"), "the shared board");
        let flow = b"format = 1\nname = \"lead-dev\"\nslots = [\"developer\"]\n\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give-developer\"\n\n[[steps]]\nid = \"give-developer\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"wait-developer\"\n\n[[steps]]\nid = \"wait-developer\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n".to_vec();
        let mut statement = v::FlowStatement {
            project_id: "p".into(),
            name: "lead-dev".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            bindings: vec![v::FlowRoleBinding {
                slot: "developer".into(),
                to: Some(v::flow_role_binding::To::Role(
                    v::TeamRole::Developer as i32,
                )),
            }],
            team_version: 1,
            issued_at_ms: real,
            expires_at_ms: real + 60 * 60 * 1000,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        statement.signature = key.sign(&agora_protocol::flow::message_of(&statement));
        // What a machine was sent since the last look, its team statements answered (`answer`) or left without one.
        let sent = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
                    answer: bool| {
            runtime.block_on(async {
                let mut got = Vec::new();
                for _ in 0..4 {
                    while let Ok(sent) = rx.try_recv() {
                        let crate::router::ToNode::Command { request, reply, .. } = sent else {
                            continue;
                        };
                        if matches!(request.command, Some(Cmd::TeamStatement(_))) && answer {
                            let _ = reply.send(v::CommandResponse {
                                result: Some(v::command_response::Result::Ok(v::CommandOk {
                                    result: Some(v::command_ok::Result::Empty(v::Empty {})),
                                })),
                                ..Default::default()
                            });
                        }
                        got.push(*request);
                    }
                    for _ in 0..50 {
                        tokio::task::yield_now().await;
                    }
                }
                got
            })
        };
        let words = |got: &[v::CommandRequest]| -> Vec<&'static str> {
            got.iter()
                .map(|r| match &r.command {
                    Some(Cmd::TeamStatement(_)) => "statement",
                    Some(Cmd::FlowEnable(_)) => "enable",
                    Some(Cmd::FlowStop(_)) => "stop",
                    _ => "other",
                })
                .collect()
        };
        let enable = v::CommandRequest {
            command: Some(Cmd::FlowEnable(v::FlowEnable {
                statement: Some(statement.clone()),
                expected_team_version: 0,
            })),
            ..Default::default()
        };
        runtime.block_on(async {
            hub.shared_flow_command(&enable, "owner", now)
                .unwrap()
                .unwrap();
        });
        let got = sent(&mut rx1, true);
        assert_eq!(words(&got), ["statement", "enable"]);
        let Some(Cmd::FlowEnable(relayed)) = &got[1].command else {
            unreachable!()
        };
        assert_eq!(
            (relayed.statement.as_ref(), relayed.expected_team_version),
            (Some(&statement), 0),
            "the owner's own statement, as signed"
        );
        assert_eq!(
            words(&sent(&mut rx2, true)),
            ["statement"],
            "no flow.shared.v1"
        );
        // The owner's Stop is relayed the same way; a machine that leaves the statement unanswered gets no flow.
        let stop = v::CommandRequest {
            command: Some(Cmd::FlowStop(v::FlowStop {
                project_id: "p".into(),
                flow_sha256: statement.flow_sha256.clone(),
                task_id: String::new(),
            })),
            ..Default::default()
        };
        runtime.block_on(async {
            hub.shared_flow_command(&stop, "owner", now)
                .unwrap()
                .unwrap();
        });
        let got = sent(&mut rx1, true);
        assert_eq!(words(&got), ["statement", "stop"]);
        let Some(Cmd::FlowStop(relayed)) = &got[1].command else {
            unreachable!()
        };
        assert_eq!(relayed.flow_sha256, statement.flow_sha256);
        // At a Welcome: the statement, then the flow as it stands (stopped).
        runtime.block_on(async { hub.give_team_statements("n1") });
        assert_eq!(
            words(&sent(&mut rx1, false)),
            ["statement"],
            "never answered"
        );
        runtime.block_on(async { hub.give_team_statements("n1") });
        assert_eq!(words(&sent(&mut rx1, true)), ["statement", "stop"]);
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-2128 S7b: the hub states a shared project's team, whole and with the grant in force, to each machine that agreed
    /// `team.leader_give.v1` and has an agent or a checkout of the project: after each stored change, at its Welcome, and when a machine
    /// finds its first checkout of the project. A machine without the capability, or without the project, gets none. ADR-0175 decision
    /// 5 (t-6332): a machine that agreed only `team.statement.v1` (it keeps statements, writes no team) gets each one as a writer does.
    #[test]
    fn the_hub_states_a_shared_team_to_the_machines_that_keep_it() {
        use agora_protocol::v1 as v;
        let dir = std::env::temp_dir().join(format!("hub-team-statement-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let event = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let checkout = |node: &str| {
            Body::CheckoutDiscovered(v::CheckoutDiscovered {
                checkout_id: format!("c-{node}"),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            })
        };
        // What the hub stated to a machine since the last look: (version, members, grant version) of each statement.
        let stated = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
            let mut got = Vec::new();
            while let Ok(sent) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = sent {
                    if let Some(v::command_request::Command::TeamStatement(c)) = request.command {
                        assert!(c.full && c.local_board_node_id.is_empty() && c.project_id == "p");
                        got.push((
                            c.team_version,
                            c.upserted.len(),
                            c.grant.map(|g| g.team_version),
                        ));
                    }
                }
            }
            got
        };
        let gives = vec![agora_protocol::handshake::TEAM_LEADER_GIVE_V1.to_string()];
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let (_l1, mut rx1) = hub.router().register("n1");
        let (_l2, mut rx2) = hub.router().register_with_capabilities("n2", gives.clone());
        let (_l3, mut rx3) = hub.router().register_with_capabilities("n3", gives);
        let keeps = vec![agora_protocol::handshake::TEAM_STATEMENT_V1.to_string()];
        let (_l4, mut rx4) = hub.router().register_with_capabilities("n4", keeps);
        let (mut n1, mut n2, mut n3, mut n4) = (
            open_session(&hub, &support, "n1"),
            open_session(&hub, &support, "n2"),
            open_session(&hub, &support, "n3"),
            open_session(&hub, &support, "n4"),
        );
        hub.ingest(&mut n1, &online("n1", 1)).unwrap();
        hub.ingest(&mut n1, &event("n1", 2, checkout("n1")))
            .unwrap();
        hub.ingest(&mut n2, &online("n2", 1)).unwrap();
        hub.ingest(&mut n2, &event("n2", 2, checkout("n2")))
            .unwrap();
        hub.ingest(&mut n3, &online("n3", 1)).unwrap();
        hub.ingest(&mut n4, &online("n4", 1)).unwrap();
        hub.ingest(&mut n4, &event("n4", 2, checkout("n4")))
            .unwrap();
        let mut started = Event::decode(agent("n2", 3, "lead").as_slice()).unwrap();
        if let Some(Body::AgentStarted(a)) = &mut started.body {
            a.first_run_id = vec![1; 16];
            a.run_id = vec![2; 16];
        }
        hub.ingest(&mut n2, &started.encode_to_vec()).unwrap();
        let list = v::BoardCall {
            from_agent: "lead".into(),
            project_id: "p".into(),
            tool: "task_list".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        let _ = hub.board_call("n2", &list, now);
        assert!(hub.boards.has("p"), "the shared board");
        assert_eq!(
            stated(&mut rx2),
            Vec::new(),
            "a team at version 0 is not stated"
        );
        let lead = v::TeamAgentIdentity {
            node_id: "n2".into(),
            agent_id: "lead".into(),
            first_run_id: vec![1; 16],
        };
        let role = v::CommandRequest {
            command: Some(v::command_request::Command::TeamRoleSet(v::TeamRoleSet {
                project_id: "p".into(),
                expected_team_version: 0,
                agent: Some(lead.clone()),
                expected_run_id: vec![2; 16],
                change: Some(v::team_role_set::Change::Role(v::TeamRole::Leader as i32)),
            })),
            ..Default::default()
        };
        hub.shared_team_command(&role, "owner", now)
            .unwrap()
            .unwrap();
        assert_eq!(stated(&mut rx2), vec![(1, 1, None)]);
        assert_eq!(stated(&mut rx4), vec![(1, 1, None)], "team.statement.v1");
        assert_eq!(stated(&mut rx1), Vec::new(), "no team.leader_give.v1");
        assert_eq!(stated(&mut rx3), Vec::new(), "nothing of the project");
        // The owner's grant: stated with it.
        let key = crate::devices::tests::Key::new();
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let mut g = v::TeamGrant {
            project_id: "p".into(),
            leader: Some(lead),
            bound_run_id: vec![2; 16],
            team_version: 2,
            actions: vec!["give".into()],
            issued_at_ms: real,
            expires_at_ms: real + agora_protocol::team_grant::DEFAULT_GRANT_MS,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        g.signature = key.sign(&agora_protocol::team_grant::message_of(&g));
        let grant = v::CommandRequest {
            command: Some(v::command_request::Command::TeamGrantSet(v::TeamGrantSet {
                project_id: "p".into(),
                expected_team_version: 1,
                change: Some(v::team_grant_set::Change::Grant(g)),
            })),
            ..Default::default()
        };
        hub.shared_team_command(&grant, "owner", now)
            .unwrap()
            .unwrap();
        assert_eq!(stated(&mut rx2), vec![(2, 1, Some(2))]);
        assert_eq!(stated(&mut rx4), vec![(2, 1, Some(2))]);
        // At a Welcome: again, to that machine only.
        hub.give_team_statements("n2");
        hub.give_team_statements("n3");
        hub.give_team_statements("n1");
        assert_eq!(stated(&mut rx2), vec![(2, 1, Some(2))]);
        assert_eq!(stated(&mut rx4), Vec::new(), "n4's Welcome is its own");
        hub.give_team_statements("n4");
        assert_eq!(stated(&mut rx4), vec![(2, 1, Some(2))]);
        assert_eq!(
            (stated(&mut rx1), stated(&mut rx3)),
            (Vec::new(), Vec::new())
        );
        // A machine that finds a checkout of the project keeps it from then on.
        hub.ingest(&mut n3, &event("n3", 2, checkout("n3")))
            .unwrap();
        assert_eq!(stated(&mut rx3), vec![(2, 1, Some(2))]);
        // The grant's expiry: stated without it.
        hub.end_expired_grants(real + agora_protocol::team_grant::DEFAULT_GRANT_MS);
        assert_eq!(stated(&mut rx2), vec![(3, 1, None)]);
        assert_eq!(stated(&mut rx3), vec![(3, 1, None)]);
        assert_eq!(stated(&mut rx4), vec![(3, 1, None)]);
        assert_eq!(stated(&mut rx1), Vec::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-2128 S7c (agora-ac's condition B): the hub takes a leader's `task_give` on a shared board only from the leader the grant in
    /// force names, on the machine the call came in on (another machine naming the leader's run, even with an agent of the same name
    /// running that run there, is refused), from the grant's bound run, under a grant not expired by its clock, to a running agent of the
    /// project on a machine that agreed on `team.leader_give.target.v1`, for an open task, within its rates. What it carries is a
    /// `TaskDispatch` with `leader_give` (the team version, the stamped run and the owner's signed grant) for the target's machine; a
    /// refusal carries nothing.
    #[test]
    fn the_hub_carries_a_leaders_give_only_from_the_bound_run_on_its_own_machine() {
        use agora_protocol::v1 as v;
        let dir = std::env::temp_dir().join(format!("hub-leader-give-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let support = support();
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let event = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let checkout = |node: &str| {
            Body::CheckoutDiscovered(v::CheckoutDiscovered {
                checkout_id: format!("c-{node}"),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            })
        };
        let running = |node: &str, seq, id: &str, first: u8, run: u8| {
            let mut started = Event::decode(agent(node, seq, id).as_slice()).unwrap();
            if let Some(Body::AgentStarted(a)) = &mut started.body {
                a.first_run_id = vec![first; 16];
                a.run_id = vec![run; 16];
            }
            started.encode_to_vec()
        };
        let give_v1 = agora_protocol::handshake::TEAM_LEADER_GIVE_V1.to_string();
        let target_v1 = agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1.to_string();
        let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
        let (_l1, _rx1) = hub
            .router()
            .register_with_capabilities("n1", vec![give_v1.clone(), target_v1]);
        let (_l2, _rx2) = hub
            .router()
            .register_with_capabilities("n2", vec![give_v1.clone()]);
        let (_l3, _rx3) = hub.router().register_with_capabilities("n3", vec![give_v1]);
        let mut sessions: Vec<_> = ["n1", "n2", "n3"]
            .iter()
            .map(|n| open_session(&hub, &support, n))
            .collect();
        for (i, n) in ["n1", "n2", "n3"].iter().enumerate() {
            hub.ingest(&mut sessions[i], &online(n, 1)).unwrap();
            hub.ingest(&mut sessions[i], &event(n, 2, checkout(n)))
                .unwrap();
        }
        // The leader on n2 (first run 1, bound run 2); b on n1; c on n3; and on n1 an agent also named `lead`, running a run 2 of its own.
        hub.ingest(&mut sessions[1], &running("n2", 3, "lead", 1, 2))
            .unwrap();
        hub.ingest(&mut sessions[0], &running("n1", 3, "b", 5, 5))
            .unwrap();
        hub.ingest(&mut sessions[0], &running("n1", 4, "lead", 1, 2))
            .unwrap();
        hub.ingest(&mut sessions[2], &running("n3", 3, "c", 6, 6))
            .unwrap();
        let call = |tool: &str, from: &str, args: &str| v::BoardCall {
            from_agent: from.into(),
            project_id: "p".into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        };
        let _ = hub.board_call("n2", &call("task_list", "lead", "{}"), now);
        assert!(hub.boards.has("p"), "the shared board");
        let _ = hub.board_call(
            "n2",
            &call("task_create", "lead", r#"{"title":"ship it"}"#),
            now,
        );
        let task = hub
            .view()
            .0
            .tasks
            .keys()
            .find_map(|k| k.strip_prefix("p/").map(str::to_owned))
            .expect("the task");
        let lead = v::TeamAgentIdentity {
            node_id: "n2".into(),
            agent_id: "lead".into(),
            first_run_id: vec![1; 16],
        };
        let role = v::CommandRequest {
            command: Some(v::command_request::Command::TeamRoleSet(v::TeamRoleSet {
                project_id: "p".into(),
                expected_team_version: 0,
                agent: Some(lead.clone()),
                expected_run_id: vec![2; 16],
                change: Some(v::team_role_set::Change::Role(v::TeamRole::Leader as i32)),
            })),
            ..Default::default()
        };
        hub.shared_team_command(&role, "owner", now)
            .unwrap()
            .unwrap();
        let key = crate::devices::tests::Key::new();
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let expires = real + agora_protocol::team_grant::DEFAULT_GRANT_MS;
        let mut g = v::TeamGrant {
            project_id: "p".into(),
            leader: Some(lead),
            bound_run_id: vec![2; 16],
            team_version: 2,
            actions: vec!["give".into()],
            issued_at_ms: real,
            expires_at_ms: expires,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            ..Default::default()
        };
        g.signature = key.sign(&agora_protocol::team_grant::message_of(&g));
        let grant = v::CommandRequest {
            command: Some(v::command_request::Command::TeamGrantSet(v::TeamGrantSet {
                project_id: "p".into(),
                expected_team_version: 1,
                change: Some(v::team_grant_set::Change::Grant(g.clone())),
            })),
            ..Default::default()
        };
        hub.shared_team_command(&grant, "owner", now)
            .unwrap()
            .unwrap();
        let give = |node: &str, from: &str, run: u8, agent: &str, task: &str, at: u64| {
            let mut c = call(
                agora_mesh::mcp::TASK_GIVE_TOOL,
                from,
                &serde_json::json!({"task_id": task, "agent": agent}).to_string(),
            );
            c.from_run_id = vec![run; 16];
            hub.board_call(node, &c, at)
        };
        let code = |a: crate::board::Answer| -> String {
            assert!(a.give.is_none(), "a refusal carries nothing");
            match a.verdict {
                crate::board::Verdict::Done {
                    result,
                    is_error: true,
                } => {
                    let text: serde_json::Value =
                        serde_json::from_str(result["content"][0]["text"].as_str().unwrap())
                            .unwrap();
                    text["error"]["code"].as_str().unwrap().to_owned()
                }
                other => panic!("{other:?}"),
            }
        };
        // Another machine naming the leader and its run: refused, even with its own `lead` running a run 2.
        assert_eq!(
            code(give("n1", "lead", 2, "b", &task, now)),
            "team.not_leader"
        );
        assert_eq!(
            code(give("n2", "lead", 3, "n1/b", &task, now)),
            "team.not_leader",
            "not the bound run"
        );
        assert_eq!(
            code(give("n2", "b", 2, "n1/b", &task, now)),
            "team.not_leader",
            "not the leader"
        );
        assert_eq!(
            code(give("n2", "lead", 2, "b", &task, now)),
            "mesh.recipient_unknown",
            "no b on n2"
        );
        assert_eq!(
            code(give("n2", "lead", 2, "n1/x", &task, now)),
            "mesh.recipient_unknown"
        );
        assert_eq!(
            code(give("n2", "lead", 2, "n1/b", "t-none", now)),
            "task.not_found"
        );
        // A task another agent holds is not open.
        let _ = hub.board_call("n3", &call("task_create", "c", r#"{"title":"held"}"#), now);
        let held = hub
            .view()
            .0
            .tasks
            .keys()
            .filter_map(|k| k.strip_prefix("p/").map(str::to_owned))
            .find(|t| *t != task)
            .expect("the second task");
        let mut claim = call(
            "task_claim",
            "c",
            &serde_json::json!({"task_id": held}).to_string(),
        );
        claim.from_run_id = vec![6; 16];
        let _ = hub.board_call("n3", &claim, now);
        assert_eq!(hub.view().0.tasks[&format!("p/{held}")].owner, "n3/c");
        assert_eq!(
            code(give("n2", "lead", 2, "n1/b", &held, now)),
            "task.not_open"
        );
        assert_eq!(
            code(give("n2", "lead", 2, "n3/c", &held, now)),
            "task.not_open",
            "a task its target already holds is not given again"
        );
        assert_eq!(
            code(give("n2", "lead", 2, "n3/c", &task, now)),
            "protocol.capability_missing",
            "a machine that does not check gives"
        );
        assert_eq!(
            code(give("n2", "lead", 2, "n1/b", &task, expires)),
            "team.grant_expired"
        );
        // The give that holds: the dispatch for n1, with the grant as the owner signed it.
        let answer = give("n2", "lead", 2, "n1/b", &task, now);
        assert!(
            matches!(
                answer.verdict,
                crate::board::Verdict::Done { is_error: true, .. }
            ),
            "an error until it is carried"
        );
        let carried = answer.give.expect("carried");
        assert_eq!(carried.to_node, "n1");
        let d = &carried.dispatch;
        assert_eq!(
            (
                d.project_id.as_str(),
                d.task_id.as_str(),
                d.agent_id.as_str(),
                d.by_user.as_str()
            ),
            ("p", task.as_str(), "b", "")
        );
        assert!(
            d.dispatch_ref.is_empty()
                && d.local_board_node_id.is_empty()
                && d.replace_claim_revision == 0
        );
        let lg = d.leader_give.as_ref().unwrap();
        assert_eq!(
            (lg.team_version, lg.from_run_id.clone(), lg.grant.clone()),
            (2, vec![2; 16], Some(g))
        );
        assert_eq!(
            code(give("n2", "lead", 2, "n1/b", &task, now + 10)),
            "mesh.rate_limited",
            "one give a second"
        );
        assert!(give("n2", "lead", 2, "n1/b", &task, now + 1_000)
            .give
            .is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-3156 (ADR-0155 decision 6, t-2931 follow-ups): a change to a shared board's team tells each changed agent with the fixed team
    /// notice (a `hub`/`team` post to its machine) while the hub's view shows it running under its first run, and no agent that is not
    /// running; a board the hub only stored, whose bound run ended meanwhile, is swept when it is loaded.
    #[test]
    fn a_shared_team_change_tells_its_running_agent_and_a_stored_board_is_swept_when_loaded() {
        use agora_protocol::v1 as v;
        let dir = std::env::temp_dir().join(format!("hub-team-notice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let support = support();
        let now = crate::server::now_ms() + crate::board::JOIN_WAIT_MS + 100;
        let event = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let checkout = |node: &str| {
            Body::CheckoutDiscovered(v::CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: node.into(),
                project_id: "p".into(),
                path: "/project".into(),
            })
        };
        let started = |seq, id: &str, first: u8, run: u8| {
            let mut e = Event::decode(agent("n2", seq, id).as_slice()).unwrap();
            if let Some(Body::AgentStarted(a)) = &mut e.body {
                a.first_run_id = vec![first; 16];
                a.run_id = vec![run; 16];
            }
            e.encode_to_vec()
        };
        let set = |id: &str, first: u8, version: u64, role: v::TeamRole, run: Option<u8>| {
            v::CommandRequest {
                command: Some(v::command_request::Command::TeamRoleSet(v::TeamRoleSet {
                    project_id: "p".into(),
                    expected_team_version: version,
                    agent: Some(v::TeamAgentIdentity {
                        node_id: "n2".into(),
                        agent_id: id.into(),
                        first_run_id: vec![first; 16],
                    }),
                    expected_run_id: run.map_or_else(Vec::new, |r| vec![r; 16]),
                    change: Some(v::team_role_set::Change::Role(role as i32)),
                })),
                ..Default::default()
            }
        };
        // What the hub sent machine n2 since the last look: (origin, from_agent, to, body) of each mesh post.
        let posts = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
            let mut got = Vec::new();
            while let Ok(sent) = rx.try_recv() {
                if let crate::router::ToNode::Command { request, .. } = sent {
                    if let Some(v::command_request::Command::MeshPost(p)) = request.command {
                        got.push((p.origin, p.from_agent, p.to, p.body));
                    }
                }
            }
            got
        };
        let notice = |to: &str| {
            (
                "hub".to_string(),
                "team".to_string(),
                to.to_string(),
                agora_mesh::broker::team::TEAM_NOTICE.to_string(),
            )
        };
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let (_link, mut rx) = hub.router().register("n2");
            let (mut n1, mut n2) = (
                open_session(&hub, &support, "n1"),
                open_session(&hub, &support, "n2"),
            );
            hub.ingest(&mut n1, &online("n1", 1)).unwrap();
            hub.ingest(&mut n1, &event("n1", 2, checkout("n1")))
                .unwrap();
            hub.ingest(&mut n2, &online("n2", 1)).unwrap();
            hub.ingest(&mut n2, &event("n2", 2, checkout("n2")))
                .unwrap();
            hub.ingest(&mut n2, &started(3, "lead", 1, 2)).unwrap();
            hub.ingest(&mut n2, &started(4, "dev", 3, 4)).unwrap();
            hub.ingest(
                &mut n2,
                &event(
                    "n2",
                    5,
                    Body::AgentExited(v::AgentExited {
                        agent_id: "dev".into(),
                        exit_code: 0,
                        ..Default::default()
                    }),
                ),
            )
            .unwrap();
            let list = v::BoardCall {
                from_agent: "lead".into(),
                project_id: "p".into(),
                tool: "task_list".into(),
                arguments_json: "{}".into(),
                ..Default::default()
            };
            let _ = hub.board_call("n2", &list, now);
            assert!(hub.boards.has("p"), "the shared board");
            posts(&mut rx);
            // The running leader, bound to its live run, is told once, with the fixed notice and nothing else.
            hub.shared_team_command(
                &set("lead", 1, 0, v::TeamRole::Leader, Some(2)),
                "owner",
                now,
            )
            .unwrap()
            .unwrap();
            assert_eq!(posts(&mut rx), [notice("lead")]);
            // An agent whose run ended may get a role, but nobody is there to tell.
            hub.shared_team_command(
                &set("dev", 3, 1, v::TeamRole::Developer, None),
                "owner",
                now,
            )
            .unwrap()
            .unwrap();
            assert_eq!(posts(&mut rx), []);
            assert_eq!(hub.boards.team("p").version(), 2);
            // The leader comes back under the same identity with a new run: its old binding goes, and it is told.
            hub.ingest(&mut n2, &started(6, "lead", 1, 5)).unwrap();
            assert_eq!(hub.boards.team("p").version(), 3);
            assert_eq!(posts(&mut rx), [notice("lead")]);
            hub.shared_team_command(
                &set("lead", 1, 3, v::TeamRole::Leader, Some(5)),
                "owner",
                now,
            )
            .unwrap()
            .unwrap();
            assert_eq!(posts(&mut rx), [notice("lead")]);
        }
        // The leader's run ends while this hub is down: opened again, the board is only stored, and a live fact sweeps loaded boards.
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let mut n2 = open_session(&hub, &support, "n2");
            hub.ingest(&mut n2, &online("n2", 7)).unwrap();
            assert!(!hub.boards.has("p"), "only stored");
            assert_eq!(
                hub.view().0.teams[&(String::new(), "p".to_string())].version,
                4
            );
            // Loaded by the next call, its team is swept: the leader keeps its role, unbound, at the next version.
            let list = v::BoardCall {
                from_agent: "lead".into(),
                project_id: "p".into(),
                tool: "task_list".into(),
                arguments_json: "{}".into(),
                ..Default::default()
            };
            let _ = hub.board_call("n2", &list, now);
            let held = hub.boards.team("p");
            assert_eq!(held.version(), 5);
            assert!(held.members().all(|(_, m)| m.binding.is_none()));
            assert_eq!(
                hub.view().0.teams[&(String::new(), "p".to_string())].version,
                5
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-6184 (ADR-0033 "Model ids"): an agent's bare model id that several providers list at their own prices is priced under the
    /// provider its machine's last `AgentKinds` answer names for its kind; before that answer, or from another machine, it has none.
    #[test]
    fn usage_prices_an_ambiguous_model_by_the_provider_its_machine_names_for_the_kind() {
        let (hub, sup) = (hub(), support());
        hub.set_prices(
            crate::usage::Catalog::from_models_dev(
                r#"{"reseller":{"models":{"dup":{"cost":{"input":1,"output":2}}}},
                    "other":{"models":{"dup":{"cost":{"input":9,"output":9}}}}}"#,
            )
            .unwrap(),
            0,
        );
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap();
        let used = agora_protocol::v1::Event {
            producer_id: "n1".into(),
            seq: 3,
            at_ms: 3,
            body: Some(Body::AgentUsageReported(
                agora_protocol::v1::AgentUsageReported {
                    agent_id: "a".into(),
                    model: "dup".into(),
                    input_tokens: 1_000,
                    ..Default::default()
                },
            )),
        }
        .encode_to_vec();
        hub.ingest(&mut s, &used).unwrap();
        let cost = |hub: &Hub| {
            let r = hub.usage_report();
            let a = r.agents.iter().find(|a| a.agent_id == "n1/a").unwrap();
            assert_eq!(a.input_tokens, 1_000, "tokens are counted either way");
            a.micro_usd
        };
        assert_eq!(cost(&hub), None, "no provider said yet: no guess");
        let shell = |provider: &str| agora_protocol::v1::AgentKind {
            kind: "shell".into(),
            provider: provider.into(),
            ..Default::default()
        };
        hub.kind_providers().note("n2", &[shell("reseller")]);
        assert_eq!(cost(&hub), None, "another machine's kinds are its own");
        hub.kind_providers().note("n1", &[shell("other")]);
        assert_eq!(cost(&hub), Some(9_000), "1000 tokens at 9 USD per million");
    }

    #[test]
    fn ingest_updates_the_view_and_the_log_together() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap();
        let (view, pos) = hub.view();
        assert_eq!(pos, 2);
        assert!(view.nodes["n1"].online);
        assert!(view.agents.contains_key("n1/a"));
        // A duplicate changes nothing and is not published.
        let sub = hub.subscribe(Some(2)).unwrap();
        assert_eq!(
            hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap(),
            Ingest::Duplicate { acked: 2 }
        );
        assert!(sub.live.try_recv().is_err());
    }

    #[test]
    fn local_board_ingest_requires_project_membership_and_rebuilds_its_writer() {
        let (hub, sup) = (hub(), support());
        let mut session = open_session(&hub, &sup, "n1");
        hub.ingest(&mut session, &online("n1", 1)).unwrap();
        let change = |seq| {
            Event {
                producer_id: "n1".into(),
                seq,
                body: Some(Body::LocalTaskBoardChanged(
                    agora_protocol::v1::LocalTaskBoardChanged {
                        team_only: false,
                        project_id: "p".into(),
                        revision: 1,
                        state: agora_protocol::v1::LocalTaskBoardState::Writable as i32,
                        task: None,
                    },
                )),
                ..Default::default()
            }
            .encode_to_vec()
        };
        let live = hub.subscribe(None).unwrap();
        assert_eq!(
            hub.ingest(&mut session, &change(2)).unwrap(),
            Ingest::Applied { acked: 2, pos: 2 }
        );
        assert!(live.live.try_recv().unwrap().event.body.is_none());
        assert!(hub.view().0.local_boards.is_empty());
        hub.ingest(&mut session, &agent("n1", 3, "a")).unwrap();
        let before_valid_board = View::rebuild(hub.store()).unwrap().0;
        assert!(before_valid_board.local_boards.is_empty());
        let replay = hub.subscribe(Some(1)).unwrap();
        assert!(replay.backlog.all().unwrap()[0].event.body.is_none());
        hub.ingest(&mut session, &change(4)).unwrap();
        let (view, pos) = hub.view();
        let (replayed, replayed_pos) = View::rebuild(hub.store()).unwrap();
        assert_eq!(pos, replayed_pos);
        assert!(view.local_boards.contains_key(&("n1".into(), "p".into())));
        assert_eq!(view.local_boards, replayed.local_boards);
    }

    /// t-4538: every window asks this for every board event. With no board adopted since its snapshot (nearly always) the answer
    /// must not wait for the hub's lock, which ingest holds most of the time under load (t-803: 50 windows dropped waiting for it).
    #[test]
    fn a_window_asks_whether_a_board_was_adopted_without_waiting_for_the_lock() {
        use agora_protocol::v1::local_task_board_changed::Task;
        let (hub, sup) = (Arc::new(hub()), support());
        let mut session = open_session(&hub, &sup, "n1");
        let mut seq = 0;
        let mut publish = |body| {
            seq += 1;
            let event = Event {
                producer_id: "n1".into(),
                seq,
                body: Some(body),
                ..Default::default()
            };
            hub.ingest(&mut session, &event.encode_to_vec()).unwrap();
        };
        let card = |revision, task_id: &str| {
            Body::LocalTaskBoardChanged(agora_protocol::v1::LocalTaskBoardChanged {
                team_only: false,
                project_id: "p".into(),
                revision,
                state: agora_protocol::v1::LocalTaskBoardState::Writable as i32,
                task: Some(Task::Upsert(agora_protocol::v1::LocalTaskBoardRow {
                    task_id: task_id.into(),
                    title: "card".into(),
                    ..Default::default()
                })),
            })
        };
        publish(Body::CheckoutDiscovered(
            agora_protocol::v1::CheckoutDiscovered {
                node_id: "n1".into(),
                checkout_id: "repo".into(),
                project_id: "p".into(),
                path: "/project".into(),
            },
        ));
        publish(Body::TaskChanged(agora_protocol::v1::TaskChanged {
            task_id: "t-2".into(),
            project_id: "p".into(),
            title: "the machine's older card".into(),
            ..Default::default()
        }));
        publish(card(1, "t-1"));
        let before = hub.view().1;
        assert!(!hub.local_board_adopted_after("n1", "p", 0));

        let held = hub.lock();
        let (answer, answered) = std::sync::mpsc::channel();
        let asking = Arc::clone(&hub);
        std::thread::spawn(move || {
            let _ = answer.send(asking.local_board_adopted_after("n1", "p", 0));
        });
        assert_eq!(
            answered.recv_timeout(std::time::Duration::from_secs(10)),
            Ok(false),
            "the answer waited for the hub's lock"
        );
        drop(held);

        // The board takes the machine's older card: windows from before see the adoption, and windows from after do not.
        publish(card(2, "t-2"));
        assert!(hub.local_board_adopted_after("n1", "p", before));
        assert!(!hub.local_board_adopted_after("n1", "p", hub.view().1));
        assert!(!hub.local_board_adopted_after("n1", "other", before));
    }

    /// t-13635 (follow-ups: "a second machine's team cannot join a board that writes a team"): a board refused for its roles alone is
    /// tried again once the node's team changed, without any card of it changing, after the back-off; a team that still has roles is
    /// refused again, at most once per back-off; a refusal for anything else is not tried again for a team change; and a hub that
    /// restarted since a refusal tries once more, then keeps to these rules.
    #[test]
    fn a_board_refused_for_its_roles_alone_is_tried_again_when_its_team_changes() {
        use agora_protocol::handshake::BOARD_JOIN_V2;
        use agora_protocol::v1::{
            BoardJoinOutcome, BoardJoinTaskState, BoardJoinTaskV2, BoardJoinV2Result,
            LocalTaskBoardChanged, LocalTaskBoardState, ProjectTeam, TeamAgentIdentity,
            TeamChanged, TeamMember, TeamRole,
        };
        const BACK_OFF: u64 = 60_000;
        let (hub, path) = hub_on_file("team-refusal-retry");
        // Links that agreed on `team.v1`, so each node's statement of its board's team is kept whole (as over a real link).
        let sup = Support {
            capabilities: vec![agora_protocol::handshake::TEAM_V1.into()],
            ..support()
        };
        let team_session = |node: &str| {
            let mut s = NodeSession::new(hub.store(), node, &sup);
            s.hello(
                &Hello {
                    capabilities: vec![agora_protocol::handshake::TEAM_V1.into()],
                    ..hello()
                },
                0,
            )
            .unwrap();
            s.resume(&Resume::default()).unwrap();
            s
        };
        let mut alpha = team_session("alpha");
        let mut beta = team_session("beta");
        let mut seqs = std::collections::BTreeMap::from([("alpha", 3u64), ("beta", 3u64)]);
        for (node, session) in [("alpha", &mut alpha), ("beta", &mut beta)] {
            hub.ingest(session, &online(node, 1)).unwrap();
            for bytes in in_project(node, 2, "p") {
                hub.ingest(session, &bytes).unwrap();
            }
        }
        // Each link stays open for the test (its capability ends with it).
        let _links: Vec<_> = ["alpha", "beta"]
            .map(|node| {
                hub.node_link_opened(node, vec![BOARD_JOIN_V2.into()], 4)
                    .unwrap()
            })
            .into();
        let leader = |node: &str| TeamMember {
            agent: Some(TeamAgentIdentity {
                node_id: node.into(),
                agent_id: "a".into(),
                first_run_id: vec![1; 16],
            }),
            role: TeamRole::Leader as i32,
            bound_run_id: Vec::new(),
        };
        let team = |node: &str, version: u64, members: Vec<TeamMember>| ProjectTeam {
            grant: None,
            refused_by: Vec::new(),
            project_id: "p".into(),
            local_board_node_id: node.into(),
            team_version: version,
            members,
        };
        // A node states its board and its team as it does over its link.
        let mut send = |hub: &Hub, node: &str, body: Body| {
            let seq = seqs.get_mut(node).unwrap();
            *seq += 1;
            let session = if node == "alpha" {
                &mut alpha
            } else {
                &mut beta
            };
            hub.ingest(
                session,
                &Event {
                    producer_id: node.into(),
                    seq: *seq,
                    at_ms: *seq,
                    body: Some(body),
                }
                .encode_to_vec(),
            )
            .unwrap();
        };
        let board = |revision: u64| {
            Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                team_only: false,
                project_id: "p".into(),
                revision,
                state: LocalTaskBoardState::Writable as i32,
                task: None,
            })
        };
        let stated = |node: &str, version: u64, members: Vec<TeamMember>| {
            Body::TeamChanged(TeamChanged {
                project_id: "p".into(),
                local_board_node_id: node.into(),
                team_version: version,
                upserted: members,
                full: true,
                ..Default::default()
            })
        };
        let snapshot = |node: &str,
                        transfer: Vec<u8>,
                        revision: u64,
                        title: &str,
                        team: Option<ProjectTeam>| BoardJoinV2Result {
            team,
            transfer_id: transfer,
            source_node_id: node.into(),
            project_id: "p".into(),
            board_revision: revision,
            tasks: vec![BoardJoinTaskV2 {
                task_id: "t-1".into(),
                title: title.into(),
                state: BoardJoinTaskState::Open as i32,
                ..Default::default()
            }],
            leases: Vec::new(),
        };
        let begin =
            |hub: &Hub, node: &str, at: u64| hub.begin_local_promotion(node, "p", at).unwrap();
        let prepared = |hub: &Hub, node: &str, at: u64| match begin(hub, node, at) {
            Some(Ok(prepare)) => prepare.transfer_id,
            other => panic!("{node} at {at}: no transfer begun: {other:?}"),
        };
        for node in ["alpha", "beta"] {
            send(&hub, node, board(1));
            send(&hub, node, stated(node, 3, vec![leader(node)]));
        }
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(6).unwrap();
        // alpha joins first, with its team: the shared board writes a team now.
        let t = prepared(&hub, "alpha", 6);
        let joined = hub
            .record_local_promotion(
                "alpha",
                "p",
                &snapshot(
                    "alpha",
                    t,
                    1,
                    "alpha's card",
                    Some(team("alpha", 3, vec![leader("alpha")])),
                ),
                7,
            )
            .unwrap();
        assert_eq!(joined.outcome(), BoardJoinOutcome::Accepted);
        assert!(hub.boards.team("p").version() > 0);
        // beta comes with roles of its own: refused, for its team alone.
        let t = prepared(&hub, "beta", 8);
        let refused = hub
            .record_local_promotion(
                "beta",
                "p",
                &snapshot(
                    "beta",
                    t,
                    1,
                    "beta's card",
                    Some(team("beta", 3, vec![leader("beta")])),
                ),
                10,
            )
            .unwrap();
        assert_eq!(refused.outcome(), BoardJoinOutcome::Refused);
        send(&hub, "beta", board(2)); // a refusal itself moves the node's revision by one
        assert_eq!(
            hub.view()
                .0
                .teams
                .get(&("beta".to_string(), "p".to_string()))
                .map(|t| t.version),
            Some(3)
        );
        // Nothing changed: never tried again, also past the back-off.
        assert_eq!(begin(&hub, "beta", 10 + BACK_OFF + 1), None);
        // Its roles changed but are not cleared: tried again after the back-off only, and refused again.
        send(
            &hub,
            "beta",
            stated(
                "beta",
                4,
                vec![TeamMember {
                    role: TeamRole::Reviewer as i32,
                    ..leader("beta")
                }],
            ),
        );
        assert_eq!(
            begin(&hub, "beta", 10 + BACK_OFF - 1),
            None,
            "a team change does not shorten the back-off"
        );
        let t = prepared(&hub, "beta", 10 + BACK_OFF);
        let at = 10 + BACK_OFF + 1;
        let again = hub
            .record_local_promotion(
                "beta",
                "p",
                &snapshot(
                    "beta",
                    t,
                    2,
                    "beta's card",
                    Some(team(
                        "beta",
                        4,
                        vec![TeamMember {
                            role: TeamRole::Reviewer as i32,
                            ..leader("beta")
                        }],
                    )),
                ),
                at,
            )
            .unwrap();
        assert_eq!(again.outcome(), BoardJoinOutcome::Refused);
        send(&hub, "beta", board(3));
        assert_eq!(
            begin(&hub, "beta", at + BACK_OFF + 1),
            None,
            "the same team is not tried again"
        );
        // Its roles cleared (what its Team tab sends): tried again after the back-off, with no card of it changed, and it joins.
        send(&hub, "beta", stated("beta", 5, Vec::new()));
        assert_eq!(begin(&hub, "beta", at + BACK_OFF - 1), None);
        let t = prepared(&hub, "beta", at + BACK_OFF);
        let in_ = hub
            .record_local_promotion(
                "beta",
                "p",
                &snapshot(
                    "beta",
                    t,
                    3,
                    "beta's card",
                    Some(team("beta", 5, Vec::new())),
                ),
                at + BACK_OFF + 1,
            )
            .unwrap();
        assert_eq!(in_.outcome(), BoardJoinOutcome::Accepted);
        let mut titles: Vec<String> = hub
            .view()
            .0
            .tasks
            .values()
            .map(|t| t.title.clone())
            .collect();
        titles.sort();
        assert_eq!(titles, ["alpha's card", "beta's card"]);
        assert_eq!(
            hub.boards.team("p").members().count(),
            1,
            "the shared team is alpha's, unchanged"
        );
        drop(_links);
        drop(hub);
        remove_db(&path);
    }

    /// t-13635: a refusal for anything but the team is not tried again for a team change; a hub that restarted since a refusal does
    /// not know why, and tries once more, after the back-off.
    #[test]
    fn a_refusal_for_another_reason_waits_for_the_board_and_a_restart_tries_once() {
        use agora_protocol::handshake::BOARD_JOIN_V2;
        use agora_protocol::v1::{
            BoardJoinOutcome, BoardJoinTaskState, BoardJoinTaskV2, BoardJoinV2Result,
            LocalTaskBoardChanged, LocalTaskBoardState, TeamChanged,
        };
        const BACK_OFF: u64 = 60_000;
        let (hub, path) = hub_on_file("other-refusal-retry");
        // Links that agreed on `team.v1`, so each node's statement of its board's team is kept whole (as over a real link).
        let sup = Support {
            capabilities: vec![agora_protocol::handshake::TEAM_V1.into()],
            ..support()
        };
        let team_session = |node: &str| {
            let mut s = NodeSession::new(hub.store(), node, &sup);
            s.hello(
                &Hello {
                    capabilities: vec![agora_protocol::handshake::TEAM_V1.into()],
                    ..hello()
                },
                0,
            )
            .unwrap();
            s.resume(&Resume::default()).unwrap();
            s
        };
        let mut source = team_session("source");
        let mut peer = team_session("peer");
        for (node, session) in [("source", &mut source), ("peer", &mut peer)] {
            hub.ingest(session, &online(node, 1)).unwrap();
            for bytes in in_project(node, 2, "p") {
                hub.ingest(session, &bytes).unwrap();
            }
        }
        let _link = hub
            .node_link_opened("source", vec![BOARD_JOIN_V2.into()], 4)
            .unwrap();
        let mut seq = 3u64;
        let mut send = |hub: &Hub, session: &mut _, body: Body| {
            seq += 1;
            hub.ingest(
                session,
                &Event {
                    producer_id: "source".into(),
                    seq,
                    at_ms: seq,
                    body: Some(body),
                }
                .encode_to_vec(),
            )
            .unwrap();
        };
        let board = |revision: u64| {
            Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                team_only: false,
                project_id: "p".into(),
                revision,
                state: LocalTaskBoardState::Writable as i32,
                task: None,
            })
        };
        send(&hub, &mut source, board(1));
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(6).unwrap();
        let Some(Ok(prepare)) = hub.begin_local_promotion("source", "p", 6).unwrap() else {
            panic!("not begun")
        };
        // A task that depends on one the join does not bring: refused, and not for a team.
        let bad = BoardJoinV2Result {
            team: None,
            transfer_id: prepare.transfer_id,
            source_node_id: "source".into(),
            project_id: "p".into(),
            board_revision: 1,
            tasks: vec![BoardJoinTaskV2 {
                task_id: "t-1".into(),
                title: "card".into(),
                state: BoardJoinTaskState::Open as i32,
                depends_on: vec!["t-9".into()],
                ..Default::default()
            }],
            leases: Vec::new(),
        };
        assert_eq!(
            hub.record_local_promotion("source", "p", &bad, 7)
                .unwrap()
                .outcome(),
            BoardJoinOutcome::Refused
        );
        send(&hub, &mut source, board(2));
        // The node's team changes: no new transfer for it.
        send(
            &hub,
            &mut source,
            Body::TeamChanged(TeamChanged {
                project_id: "p".into(),
                local_board_node_id: "source".into(),
                team_version: 1,
                full: true,
                ..Default::default()
            }),
        );
        assert_eq!(
            hub.view()
                .0
                .teams
                .get(&("source".to_string(), "p".to_string()))
                .map(|t| t.version),
            Some(1)
        );
        assert_eq!(
            hub.begin_local_promotion("source", "p", 7 + BACK_OFF + 1)
                .unwrap(),
            None
        );
        // A restart forgets why: once more after the back-off, then no more after that one's refusal.
        drop(_link);
        drop(hub);
        let hub = Hub::open_at(SqliteStore::open(&path).unwrap(), 7 + BACK_OFF + 2).unwrap();
        // Both machines connect again (the hub counts them offline until they do).
        let _link = hub
            .node_link_opened("source", vec![BOARD_JOIN_V2.into()], 7 + BACK_OFF + 2)
            .unwrap();
        let _peer_link = hub
            .node_link_opened("peer", Vec::new(), 7 + BACK_OFF + 2)
            .unwrap();
        let Some(Ok(again)) = hub
            .begin_local_promotion("source", "p", 7 + BACK_OFF + 3)
            .unwrap()
        else {
            panic!("a restarted hub tries once more")
        };
        let bad = BoardJoinV2Result {
            transfer_id: again.transfer_id,
            board_revision: 2,
            ..bad
        };
        assert_eq!(
            hub.record_local_promotion("source", "p", &bad, 7 + BACK_OFF + 4)
                .unwrap()
                .outcome(),
            BoardJoinOutcome::Refused
        );
        assert_eq!(
            hub.begin_local_promotion("source", "p", 7 + 3 * BACK_OFF)
                .unwrap(),
            None,
            "once, no more"
        );
        drop((_link, _peer_link));
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn local_review_promotion_is_atomic_and_its_receipt_and_grant_survive_restart() {
        use agora_protocol::handshake::BOARD_JOIN_V2;
        use agora_protocol::v1::{
            BoardJoinLeaseBatch, BoardJoinOutcome, BoardJoinTaskState, BoardJoinTaskV2,
            BoardJoinV2Result, LocalTaskBoardChanged, LocalTaskBoardState, TaskAnchor,
            TaskOwnerContext, TaskReview, TaskReviewState,
        };
        let (hub, path) = hub_on_file("local-promotion");
        let sup = support();
        let mut source = open_session(&hub, &sup, "source");
        let mut peer = open_session(&hub, &sup, "peer");
        let run = vec![7; 16];
        for (node, session) in [("source", &mut source), ("peer", &mut peer)] {
            hub.ingest(session, &online(node, 1)).unwrap();
            for bytes in in_project(node, 2, "p") {
                let mut event = Event::decode(bytes.as_slice()).unwrap();
                if let Some(Body::AgentStarted(agent)) = &mut event.body {
                    agent.run_id.clone_from(&run);
                }
                hub.ingest(session, &event.encode_to_vec()).unwrap();
            }
        }
        let (_link, _commands, _) = hub
            .node_link_opened("source", vec![BOARD_JOIN_V2.into()], 4)
            .unwrap();
        let publish = |hub: &Hub, session: &mut _, seq, revision, state: LocalTaskBoardState| {
            hub.ingest(
                session,
                &Event {
                    producer_id: "source".into(),
                    seq,
                    at_ms: seq,
                    body: Some(Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                        team_only: false,
                        project_id: "p".into(),
                        revision,
                        state: state as i32,
                        task: None,
                    })),
                }
                .encode_to_vec(),
            )
            .unwrap();
        };
        publish(&hub, &mut source, 4, 1, LocalTaskBoardState::Writable);
        assert!(hub
            .begin_local_promotion("source", "p", 5)
            .unwrap()
            .is_none());
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(6).unwrap();
        let prepare = hub
            .begin_local_promotion("source", "p", 6)
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            hub.begin_local_promotion("source", "p", 6).unwrap(),
            Some(Ok(prepare.clone()))
        );
        let anchor = TaskAnchor {
            agent_id: "source/a".into(),
            captured_at_ms: 2,
            context: Some(TaskOwnerContext {
                run_id: run.clone(),
                head: "a".repeat(40),
                ..Default::default()
            }),
        };
        let first = BoardJoinTaskV2 {
            fields: None,
            task_id: "t-1".into(),
            title: "parent".into(),
            creator_agent_id: "a".into(),
            owner_agent_id: "a".into(),
            state: BoardJoinTaskState::Review as i32,
            report_summary: Some("review the result".into()),
            report_refs: vec!["a.rs".into()],
            review: Some(TaskReview {
                report_revision: 3,
                reporting_agent_id: "a".into(),
                reported_at_ms: 2,
                state: TaskReviewState::Pending as i32,
                ..Default::default()
            }),
            anchor: Some(anchor.clone()),
            ..Default::default()
        };
        let second = BoardJoinTaskV2 {
            fields: Some(v1::TaskFields {
                priority: v1::TaskPriority::High.into(),
                labels: vec!["QA".into()],
                release_reason: "Switching tasks".into(),
                released_by: "a".into(),
                ..Default::default()
            }),
            task_id: "t-2".into(),
            title: "child".into(),
            state: BoardJoinTaskState::Open as i32,
            parent_task_id: Some("t-1".into()),
            depends_on: vec!["t-1".into()],
            ..Default::default()
        };
        let mut snapshot = BoardJoinV2Result {
            team: None,
            transfer_id: prepare.transfer_id,
            source_node_id: "source".into(),
            project_id: "p".into(),
            board_revision: 2,
            tasks: vec![second, first],
            leases: vec![BoardJoinLeaseBatch {
                lease_id: "l-20".into(),
                agent_id: "a".into(),
                run_id: run,
                paths: vec!["src/a.rs".into(), "src/b.rs".into()],
                expires_at_ms: 300_000,
            }],
        };
        // A bad graph cannot leave behind even part of the task tree or lease.
        snapshot.tasks[0].depends_on[0] = "t-999".into();
        let refused = hub
            .record_local_promotion("source", "p", &snapshot, 7)
            .unwrap();
        assert_eq!(refused.outcome(), BoardJoinOutcome::Refused);
        assert!(hub.view().0.tasks.is_empty());
        assert!(hub.view().0.leases.is_empty());
        publish(&hub, &mut source, 5, 2, LocalTaskBoardState::Frozen);
        assert_eq!(
            hub.begin_local_promotion("source", "p", 8).unwrap(),
            Some(Err(refused.clone()))
        );
        let refused_snapshot = snapshot.clone();
        publish(&hub, &mut source, 6, 4, LocalTaskBoardState::Writable);
        assert!(hub
            .begin_local_promotion("source", "p", 60_006)
            .unwrap()
            .is_none());
        let prepare = hub
            .begin_local_promotion("source", "p", 60_007)
            .unwrap()
            .unwrap()
            .unwrap();
        snapshot.transfer_id = prepare.transfer_id;
        snapshot.board_revision = 5;
        snapshot.tasks[0].depends_on[0] = "t-1".into();
        let held = hub.board_call(
            "peer",
            &board_call_0115(
                "p",
                "lease_acquire",
                r#"{"paths":["src/b.rs"],"ttl_s":120}"#,
            ),
            60_007,
        );
        let crate::board::Verdict::Done {
            result,
            is_error: false,
        } = held.verdict
        else {
            panic!("{:?}", held.verdict);
        };
        let lease = agora_mesh::mcp::tool_result_value(&result).unwrap();
        let conflict = hub
            .record_local_promotion("source", "p", &snapshot, 60_008)
            .unwrap();
        assert_eq!(conflict.outcome(), BoardJoinOutcome::Refused);
        let latest_refusal = snapshot.clone();
        assert!(hub.view().0.tasks.is_empty());
        assert_eq!(hub.view().0.leases.len(), 1);
        let released = hub.board_call(
            "peer",
            &board_call_0115(
                "p",
                "lease_release",
                &serde_json::json!({"lease_id":lease["lease_id"]}).to_string(),
            ),
            60_009,
        );
        assert!(matches!(
            released.verdict,
            crate::board::Verdict::Done {
                is_error: false,
                ..
            }
        ));
        publish(&hub, &mut source, 7, 7, LocalTaskBoardState::Writable);
        let prepare = hub
            .begin_local_promotion("source", "p", 120_008)
            .unwrap()
            .unwrap()
            .unwrap();
        snapshot.transfer_id = prepare.transfer_id;
        snapshot.board_revision = 8;
        *hub.superseded.lock().unwrap() = Some(Some((
            agora_protocol::v1::HubRecord::default(),
            std::time::Instant::now(),
        )));
        assert!(hub
            .record_local_promotion("source", "p", &snapshot, 120_009)
            .is_err());
        assert!(hub.view().0.tasks.is_empty() && hub.view().0.leases.is_empty());
        *hub.superseded.lock().unwrap() = Some(None);
        hub.store().lock().unwrap().execute_batch(
            "CREATE TRIGGER fail_promotion BEFORE INSERT ON settings WHEN NEW.key = 'board.p' BEGIN SELECT RAISE(ABORT, 'disk'); END;"
        ).unwrap();
        assert!(hub
            .record_local_promotion("source", "p", &snapshot, 120_010)
            .is_err());
        assert!(hub.view().0.tasks.is_empty());
        assert!(hub.view().0.leases.is_empty());
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_promotion;")
            .unwrap();
        // ADR-0155 (t-2931 slice 3d-2): the board brings its team, its leader bound to a run that ended during the freeze.
        snapshot.team = Some(v1::ProjectTeam {
            grant: None,
            refused_by: Vec::new(),
            project_id: "p".into(),
            local_board_node_id: "source".into(),
            team_version: 3,
            members: vec![v1::TeamMember {
                agent: Some(v1::TeamAgentIdentity {
                    node_id: "source".into(),
                    agent_id: "a".into(),
                    first_run_id: vec![1; 16],
                }),
                role: v1::TeamRole::Leader as i32,
                bound_run_id: vec![9; 16],
            }],
        });
        let accepted = hub
            .record_local_promotion("source", "p", &snapshot, 120_011)
            .unwrap();
        assert_eq!(accepted.outcome(), BoardJoinOutcome::Accepted);
        // Installed at 3, then its binding to a run the hub does not see live unbound at 4 (agora-ac's P2); the role stays.
        let team = hub.boards.team("p");
        assert_eq!(team.version(), 4);
        assert!(team
            .members()
            .all(|(_, m)| m.binding.is_none() && m.role == agora_core::team::Role::Leader));
        assert_eq!(
            hub.view().0.teams[&(String::new(), "p".to_string())].version,
            4
        );
        assert_eq!(accepted.task_ids.len(), 2);
        assert_eq!(accepted.lease_ids.len(), 1);
        assert_ne!(accepted.lease_ids[0].shared_lease_id, "l-20");
        let shared_parent = &accepted.task_ids[0].shared_task_id;
        let shared_child = &accepted.task_ids[1].shared_task_id;
        assert_eq!(
            hub.view().0.tasks[&format!("p/{shared_parent}")].anchor,
            Some(anchor)
        );
        assert_eq!(
            hub.view().0.tasks[&format!("p/{shared_child}")]
                .parent_task_id
                .as_deref(),
            Some(shared_parent.as_str())
        );
        let child_fields = hub.view().0.tasks[&format!("p/{shared_child}")]
            .fields
            .clone()
            .unwrap();
        assert_eq!(child_fields.priority(), v1::TaskPriority::High);
        assert_eq!(child_fields.labels, ["QA"]);
        assert_eq!(child_fields.release_reason, "Switching tasks");
        assert_eq!(child_fields.released_by, "source/a");
        assert_eq!(hub.view().0.leases.len(), 2);
        publish(&hub, &mut source, 8, 9, LocalTaskBoardState::Promoted);
        drop(hub);
        let hub = Hub::open_at(SqliteStore::open(&path).unwrap(), 120_012).unwrap();
        assert!(hub
            .record_local_promotion("source", "p", &refused_snapshot, 120_013)
            .is_err());
        assert_eq!(
            hub.record_local_promotion("source", "p", &latest_refusal, 120_013)
                .unwrap(),
            conflict
        );
        assert_eq!(
            hub.record_local_promotion("source", "p", &snapshot, 120_011)
                .unwrap(),
            accepted
        );
        let (_link, _commands, _) = hub
            .node_link_opened("source", vec![BOARD_JOIN_V2.into()], 120_012)
            .unwrap();
        let rows = hub.board_call("source", &board_call_0115("p", "task_list", "{}"), 120_013);
        let crate::board::Verdict::Done {
            result,
            is_error: false,
        } = rows.verdict
        else {
            panic!("{:?}", rows.verdict)
        };
        let list = agora_mesh::mcp::tool_result_value(&result).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 2);
        let report = hub
            .task_review_read(
                &agora_protocol::v1::TaskReviewRead {
                    project_id: "p".into(),
                    task_id: shared_parent.clone(),
                    report_revision: 3,
                },
                None,
                120_013,
            )
            .unwrap();
        assert_eq!(report.summary, "review the result");
        assert_eq!(report.refs, ["a.rs"]);
        let release =
            serde_json::json!({"lease_id":accepted.lease_ids[0].shared_lease_id}).to_string();
        let released = hub.board_call(
            "source",
            &board_call_0115("p", "lease_release", &release),
            14,
        );
        assert!(matches!(
            released.verdict,
            crate::board::Verdict::Done {
                is_error: false,
                ..
            }
        ));
        assert!(hub.view().0.leases.is_empty());
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn one_nodes_checkout_cannot_authorize_another_nodes_local_board() {
        let (hub, support) = (hub(), support());
        let mut a = open_session(&hub, &support, "a");
        let mut b = open_session(&hub, &support, "b");
        let checkout = |node: &str| {
            Event {
                producer_id: "a".into(),
                seq: 1,
                body: Some(Body::CheckoutDiscovered(
                    agora_protocol::v1::CheckoutDiscovered {
                        checkout_id: "repo".into(),
                        project_id: "p".into(),
                        node_id: node.into(),
                        path: "/project".into(),
                    },
                )),
                ..Default::default()
            }
            .encode_to_vec()
        };
        assert!(hub.ingest(&mut a, &checkout("b")).is_err());
        hub.ingest(&mut a, &checkout("a")).unwrap();
        assert!(hub.view().0.local_board_member("a", "p"));
        assert!(!hub.view().0.local_board_member("b", "p"));
        let event = Event {
            producer_id: "b".into(),
            seq: 1,
            body: Some(Body::LocalTaskBoardChanged(
                agora_protocol::v1::LocalTaskBoardChanged {
                    team_only: false,
                    project_id: "p".into(),
                    revision: 1,
                    state: agora_protocol::v1::LocalTaskBoardState::Writable as i32,
                    task: None,
                },
            )),
            ..Default::default()
        };
        assert_eq!(
            hub.ingest(&mut b, &event.encode_to_vec()).unwrap(),
            Ingest::Applied { acked: 1, pos: 2 }
        );
        assert!(hub.view().0.local_boards.is_empty());
    }

    #[test]
    fn f372_the_ingested_event_counter_does_not_wrap_after_saturation() {
        let (hub, sup) = (hub(), support());
        hub.metrics
            .events_ingested
            .store(u64::MAX, std::sync::atomic::Ordering::Relaxed);
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        assert_eq!(
            hub.metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );
    }

    #[test]
    fn the_ingested_event_counter_still_reaches_its_maximum() {
        let (hub, sup) = (hub(), support());
        hub.metrics
            .events_ingested
            .store(u64::MAX - 1, std::sync::atomic::Ordering::Relaxed);
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        assert_eq!(
            hub.metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );
    }

    #[test]
    fn verifies_f372_ingested_counter_saturation_for_applied_resynced_and_near_max_events() {
        let sup = support();

        let applied = hub();
        applied
            .metrics
            .events_ingested
            .store(u64::MAX, std::sync::atomic::Ordering::Relaxed);
        let mut applied_session = open_session(&applied, &sup, "applied");
        applied
            .ingest(&mut applied_session, &online("applied", 1))
            .unwrap();
        assert_eq!(
            applied
                .metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );

        let resynced = hub();
        resynced
            .metrics
            .events_ingested
            .store(u64::MAX, std::sync::atomic::Ordering::Relaxed);
        let mut resynced_session = open_session(&resynced, &sup, "resynced");
        resynced_session.snapshot_required(9).unwrap();
        assert!(matches!(
            resynced.ingest(&mut resynced_session, &online("resynced", 7)),
            Ok(Ingest::Resynced { .. })
        ));
        assert_eq!(
            resynced
                .metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );

        let near = hub();
        near.metrics
            .events_ingested
            .store(u64::MAX - 1, std::sync::atomic::Ordering::Relaxed);
        let mut near_session = open_session(&near, &sup, "near");
        near.ingest(&mut near_session, &online("near", 1)).unwrap();
        assert_eq!(
            near.metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );
    }

    #[test]
    fn f375_subscriber_drop_metrics_do_not_wrap_after_saturation() {
        let dropped_after_publish = |starting| {
            let hub = hub();
            let (tx, rx) = sync_channel(1);
            drop(rx);
            let mut inner = hub.lock();
            inner.subs.push(tx);
            inner.subs_dropped = starting;
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Hub::publish(
                    &mut inner,
                    Delivered {
                        pos: 1,
                        event: Arc::new(Event {
                            producer_id: "n".into(),
                            seq: 1,
                            at_ms: 1,
                            body: None,
                        }),
                    },
                );
            }))
            .map(|()| inner.subs_dropped)
            .map_err(|_| ())
        };

        assert_eq!(dropped_after_publish(u64::MAX - 1), Ok(u64::MAX));
        println!("CONTROL OK");

        let actual = dropped_after_publish(u64::MAX);
        println!("EXPECTED: Ok({})", u64::MAX);
        println!("ACTUAL: {actual:?}");
        if actual == Ok(u64::MAX) {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, Ok(u64::MAX));
    }

    #[test]
    fn verifies_f375_subscriber_drop_metrics_are_monotonic_at_boundaries() {
        let dropped_after = |starting, subscribers| {
            let hub = hub();
            let mut inner = hub.lock();
            for _ in 0..subscribers {
                let (tx, rx) = sync_channel(1);
                drop(rx);
                inner.subs.push(tx);
            }
            inner.subs_dropped = starting;
            Hub::publish(
                &mut inner,
                Delivered {
                    pos: 1,
                    event: Arc::new(Event {
                        producer_id: "n".into(),
                        seq: 1,
                        at_ms: 1,
                        body: None,
                    }),
                },
            );
            inner.subs_dropped
        };

        assert_eq!(dropped_after(7, 0), 7);
        assert_eq!(dropped_after(2, 3), 5);
        assert_eq!(dropped_after(u64::MAX - 1, 2), u64::MAX);
        println!("FIX VERIFIED");
    }

    /// ADR-0054: the event a node's resync lands on goes into the view and to subscribers like any applied one.
    #[test]
    fn a_resynced_event_is_published_and_folded_into_the_view() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let sub = hub.subscribe(Some(1)).unwrap();
        s.snapshot_required(9).unwrap();
        assert_eq!(
            hub.ingest(&mut s, &agent("n1", 7, "a")).unwrap(),
            Ingest::Resynced {
                acked: 7,
                pos: 2,
                from_seq: 2,
                to_seq: 6
            }
        );
        assert!(hub.view().0.agents.contains_key("n1/a"));
        assert_eq!(sub.live.try_recv().map(|d| d.pos).ok(), Some(2));
    }

    #[test]
    fn a_closed_agent_can_be_forgotten_but_a_running_one_cannot() {
        use agora_protocol::{v1::AgentExited, ErrorCode};
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap();
        // Running: refused, and nothing was recorded.
        let e = hub.forget_agent("n1/a", 5).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentRunning);
        assert_eq!(hub.view().1, 2);
        assert_eq!(
            hub.forget_agent("n1/nobody", 5).unwrap_err().code,
            ErrorCode::AgentNotFound
        );
        let exited = Event {
            producer_id: "n1".into(),
            seq: 3,
            at_ms: 3,
            body: Some(Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            })),
        }
        .encode_to_vec();
        hub.ingest(&mut s, &exited).unwrap();
        let sub = hub.subscribe(Some(3)).unwrap();
        hub.forget_agent("n1/a", 6).unwrap();
        // Clients hear of it as an event; the event is in the log, the agent's history is not rewritten, and asking again is harmless.
        let heard = sub.live.try_recv().unwrap();
        assert!(matches!(heard.event.body, Some(Body::AgentForgotten(_))));
        assert_eq!(hub.view().1, 4);
        hub.forget_agent("n1/a", 7).unwrap();
        assert_eq!(hub.view().1, 4);
        let (view, _) = hub.view();
        assert!(view.agents["n1/a"].forgotten);
        assert!(!view.agents["n1/a"].running);
    }

    /// ADR-0108: a forget is owed to the agent's node in the store, so a hub restart keeps it; a second forget is owed once; forgetting
    /// the machine drops what it was owed.
    #[test]
    fn a_forget_is_owed_to_the_agents_node_across_a_restart_until_the_machine_is_forgotten() {
        use agora_protocol::v1::AgentExited;
        let path =
            std::env::temp_dir().join(format!("agora-hub-forgets-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let sup = support();
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let mut s = open_session(&hub, &sup, "n1");
            hub.ingest(&mut s, &online("n1", 1)).unwrap();
            hub.ingest(&mut s, &agent("n1", 2, "agent-3")).unwrap();
            assert!(hub.forget_agent("n1/agent-3", 3).is_err(), "it runs");
            assert!(
                hub.forgets().pending("n1").is_empty(),
                "a refused forget is owed to nobody"
            );
            let exited = Event {
                producer_id: "n1".into(),
                seq: 3,
                at_ms: 3,
                body: Some(Body::AgentExited(AgentExited {
                    agent_id: "agent-3".into(),
                    exit_code: 0,
                    ..Default::default()
                })),
            };
            hub.ingest(&mut s, &exited.encode_to_vec()).unwrap();
            assert_eq!(
                hub.forget_agent("n1/agent-3", 4).unwrap(),
                ("n1".to_string(), "agent-3".to_string())
            );
            hub.forget_agent("n1/agent-3", 5).unwrap();
            assert_eq!(hub.forgets().pending("n1"), vec!["agent-3"]);
        }
        // A new hub process on the same store: still owed.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert_eq!(hub.forgets().pending("n1"), vec!["agent-3"]);
        hub.forgets().answered("n1", "agent-3").unwrap();
        assert!(hub.forgets().pending("n1").is_empty());
        // The machine is forgotten: what it was owed goes.
        hub.forget_agent("n1/agent-3", 6).unwrap();
        assert_eq!(hub.forgets().pending("n1"), vec!["agent-3"]);
        hub.forget_node("n1", false, 7).unwrap();
        assert!(hub.forgets().pending("n1").is_empty());
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0132: a link that opens writes the published part of what it negotiated, right after its `NodeLink { up }`.
    #[test]
    fn an_opened_link_publishes_what_it_negotiated_of_the_published_list() {
        let hub = hub();
        let (_reg, _cmds, generation) = hub
            .node_link_opened(
                "n1",
                vec!["fleet.status.v1".into(), "task.dispatch".into()],
                1,
            )
            .unwrap();
        let (view, _) = hub.view();
        assert_eq!(
            view.nodes["n1"].capabilities,
            Some((generation, vec!["task.dispatch".to_string()]))
        );
    }

    /// ADR-0157 Amendment B: the owner forgets a known folder of an offline machine. The hub records the hub-only
    /// `KnownFolderForgotten`, its view and snapshot leave out that machine's checkouts (with their worktrees) and workspaces at
    /// exactly that path, and keep the same path on another machine and the machine's other folders; a path it does not list for that
    /// machine is refused with nothing recorded; the folder announced again is listed again.
    #[test]
    fn the_owner_forgets_a_known_folder_until_its_machine_announces_it_again() {
        use agora_protocol::v1::{CheckoutDiscovered, WorkspaceRegistered, WorktreeCreated};
        use agora_protocol::ErrorCode;
        let (hub, sup) = (hub(), support());
        let mut s1 = open_session(&hub, &sup, "n1");
        let mut s2 = open_session(&hub, &sup, "n2");
        let ev = |node: &str, seq: u64, body: Body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let checkout = |node: &str, id: &str, path: &str| {
            Body::CheckoutDiscovered(CheckoutDiscovered {
                checkout_id: id.into(),
                node_id: node.into(),
                project_id: "p".into(),
                path: path.into(),
            })
        };
        hub.ingest(&mut s1, &online("n1", 1)).unwrap();
        hub.ingest(&mut s1, &ev("n1", 2, checkout("n1", "c-old", "/code/old")))
            .unwrap();
        hub.ingest(
            &mut s1,
            &ev("n1", 3, checkout("n1", "c-keep", "/code/keep")),
        )
        .unwrap();
        hub.ingest(
            &mut s1,
            &ev(
                "n1",
                4,
                Body::WorktreeCreated(WorktreeCreated {
                    worktree_id: "w-old".into(),
                    checkout_id: "c-old".into(),
                    path: "/code/old-wt".into(),
                    branch: "b".into(),
                }),
            ),
        )
        .unwrap();
        hub.ingest(
            &mut s1,
            &ev(
                "n1",
                5,
                Body::WorkspaceRegistered(WorkspaceRegistered {
                    workspace_id: "ws-old".into(),
                    node_id: "n1".into(),
                    project_id: "p".into(),
                    path: "/code/old".into(),
                    ..Default::default()
                }),
            ),
        )
        .unwrap();
        hub.ingest(&mut s2, &online("n2", 1)).unwrap();
        hub.ingest(&mut s2, &ev("n2", 2, checkout("n2", "c-old", "/code/old")))
            .unwrap();

        // Not a folder of that machine: refused, nothing recorded.
        let before = hub.view().1;
        for (node, path) in [
            ("n1", "/code/gone"),
            ("n9", "/code/old"),
            ("n1", "/code/old/"),
        ] {
            let e = hub.forget_known_folder(node, path, 10).unwrap_err();
            assert_eq!(
                (e.code, e.params.get("field")),
                (
                    ErrorCode::ProtocolInvalidMessage,
                    Some(&agora_protocol::ParamValue::Str("path".into()))
                ),
                "{node} {path}"
            );
        }
        assert_eq!(hub.view().1, before);

        let sub = hub.subscribe(Some(hub.view().1)).unwrap();
        hub.forget_known_folder("n1", "/code/old", 11).unwrap();
        let heard = sub.live.try_recv().unwrap();
        assert_eq!(heard.event.producer_id, crate::ca::RESERVED_HUB_ID);
        assert!(matches!(
            heard.event.body,
            Some(Body::KnownFolderForgotten(ref f)) if f.node_id == "n1" && f.path == "/code/old"
        ));
        let (view, _) = hub.view();
        assert!(!view.checkouts.contains_key("n1/c-old"));
        assert!(
            !view.worktrees.contains_key("n1/w-old"),
            "its worktree goes with it"
        );
        assert!(!view.workspaces.contains_key("n1/ws-old"));
        assert!(
            view.checkouts.contains_key("n1/c-keep"),
            "the machine's other folder stays"
        );
        assert!(
            view.checkouts.contains_key("n2/c-old"),
            "the same path on another machine stays"
        );
        let shown = crate::server::snapshot_of(&view, 0);
        let paths: Vec<_> = shown
            .checkouts
            .iter()
            .map(|c| (c.node_id.as_str(), c.path.as_str()))
            .collect();
        assert!(!paths.contains(&("n1", "/code/old")), "{paths:?}");
        assert!(paths.contains(&("n2", "/code/old")) && paths.contains(&("n1", "/code/keep")));
        assert_eq!(
            hub.forget_known_folder("n1", "/code/old", 12)
                .unwrap_err()
                .code,
            ErrorCode::ProtocolInvalidMessage,
            "forgotten already"
        );

        // The folder came back: the machine announces it again, and it is listed again.
        hub.ingest(&mut s1, &ev("n1", 6, checkout("n1", "c-old", "/code/old")))
            .unwrap();
        assert!(hub.view().0.checkouts.contains_key("n1/c-old"));
    }

    /// ADR-0157 Amendment B (agent-224's review): a folder a running agent works in exists, so it is not forgotten
    /// (`reason=in_use`, nothing recorded); once the agent stops it is, and no agent keeps pointing at the workspace that went.
    #[test]
    fn a_folder_a_running_agent_works_in_is_not_forgotten_until_it_stops() {
        use agora_protocol::v1::{AgentExited, AgentWorkspaceBound, WorkspaceRegistered};
        use agora_protocol::{ErrorCode, ParamValue};
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let ev = |seq: u64, body: Body| {
            Event {
                producer_id: "n1".into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let workspace = Body::WorkspaceRegistered(WorkspaceRegistered {
            workspace_id: "ws".into(),
            node_id: "n1".into(),
            project_id: "p".into(),
            path: "/code/old".into(),
            ..Default::default()
        });
        hub.ingest(&mut s, &ev(2, workspace)).unwrap();
        hub.ingest(&mut s, &agent("n1", 3, "a")).unwrap();
        let bound = Body::AgentWorkspaceBound(AgentWorkspaceBound {
            agent_id: "a".into(),
            workspace_id: "ws".into(),
        });
        hub.ingest(&mut s, &ev(4, bound)).unwrap();

        let before = hub.view().1;
        let e = hub.forget_known_folder("n1", "/code/old", 5).unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage);
        assert_eq!(e.params.get("field"), Some(&ParamValue::Str("path".into())));
        assert_eq!(
            e.params.get("reason"),
            Some(&ParamValue::Str("in_use".into()))
        );
        assert_eq!(hub.view().1, before, "nothing recorded");

        let exited = Body::AgentExited(AgentExited {
            agent_id: "a".into(),
            exit_code: 0,
            ..Default::default()
        });
        hub.ingest(&mut s, &ev(5, exited)).unwrap();
        hub.forget_known_folder("n1", "/code/old", 6).unwrap();
        let (view, _) = hub.view();
        assert!(!view.workspaces.contains_key("n1/ws"));
        assert!(
            !view.agent_workspaces.contains_key("n1/a"),
            "{:?}",
            view.agent_workspaces
        );
    }

    #[test]
    fn an_offline_machine_can_be_forgotten_and_comes_back_when_it_connects() {
        use agora_protocol::{v1::AgentExited, ErrorCode};
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.ingest(&mut s, &agent("n1", 2, "closed")).unwrap();
        hub.ingest(&mut s, &agent("n1", 3, "running")).unwrap();
        let exited = Event {
            producer_id: "n1".into(),
            seq: 4,
            at_ms: 4,
            body: Some(Body::AgentExited(AgentExited {
                agent_id: "closed".into(),
                exit_code: 0,
                ..Default::default()
            })),
        };
        hub.ingest(&mut s, &exited.encode_to_vec()).unwrap();
        // Connected: refused, nothing recorded. Unknown: refused.
        let before = hub.view().1;
        assert_eq!(
            hub.forget_node("n1", false, 5).unwrap_err().code,
            ErrorCode::NodeOnline
        );
        assert_eq!(
            hub.forget_node("nobody", false, 5).unwrap_err().code,
            ErrorCode::NodeUnknown
        );
        assert_eq!(hub.view().1, before);

        hub.node_link_closed(reg, generation, false, 5, 5);
        let sub = hub.subscribe(Some(hub.view().1)).unwrap();
        hub.forget_node("n1", false, 6).unwrap();
        let heard = sub.live.try_recv().unwrap();
        assert!(matches!(heard.event.body, Some(Body::NodeForgotten(_))));
        // Kept in the hub's records, left out of what clients are shown.
        let (view, _) = hub.view();
        assert!(view.nodes["n1"].forgotten);
        assert!(view.agents["n1/closed"].forgotten && view.agents["n1/running"].forgotten);
        let shown = crate::server::snapshot_of(&view, 0);
        assert!(shown.nodes.is_empty(), "{:?}", shown.nodes);
        assert!(shown.agents.is_empty(), "{:?}", shown.agents);
        // Asking again is harmless.
        let at = hub.view().1;
        hub.forget_node("n1", false, 7).unwrap();
        assert_eq!(hub.view().1, at);

        // It connects again: listed again, with the agent it still runs; the one closed before stays forgotten.
        let _back = hub.node_link_opened("n1", Vec::new(), 8).unwrap();
        let (view, _) = hub.view();
        assert!(!view.nodes["n1"].forgotten);
        let shown = crate::server::snapshot_of(&view, 0);
        assert_eq!(shown.nodes.len(), 1);
        let agents: Vec<&str> = shown.agents.iter().map(|a| a.agent_id.as_str()).collect();
        assert_eq!(agents, ["n1/running"]);
    }

    /// t-832 F2230: ADR-0119 decision 12, a standing grant ends "when its machine is forgotten". A chain grant on a target matches
    /// the chain's root as the hub writes it, and the hub kept writing the forgotten machine as the root of its chain's helpers on
    /// other machines, so the grant kept covering their starts. Now they keep their depth and lose the root.
    #[test]
    fn a_forgotten_machine_roots_no_chain_and_its_helpers_keep_their_depth() {
        let (hub, sup) = (hub(), support());
        // A helper `agent-9` on `x`, started for `mac`'s person-started agent `agent-3` (run [1; 16]); one `x` asked another of `y`.
        let chain = hub.helpers().chain_of("mac", "agent-3", &[1; 16]);
        hub.helpers()
            .carry("mac", "agent-3", "x", &[7; 16], (chain, None), 1)
            .unwrap();
        hub.helpers().result("x", "mac", &[7; 16], "agent-9", 2);
        hub.helpers()
            .agent_started("x", "agent-9", "mac", "agent-3", (true, &[2; 16], "p"), 3);
        let chain = hub.helpers().chain_of("x", "agent-9", &[2; 16]);
        assert_eq!((chain.root_node.as_str(), chain.depth), ("mac", 1));
        // A start `mac` asked of `y` that still waits for its result.
        let chain = hub.helpers().chain_of("mac", "agent-3", &[1; 16]);
        hub.helpers()
            .carry("mac", "agent-3", "y", &[8; 16], (chain, None), 3)
            .unwrap();
        // `mac` was online, goes offline, and the owner forgets it.
        let mut s = open_session(&hub, &sup, "mac");
        let (reg, _cmds, generation) = hub.node_link_opened("mac", Vec::new(), 4).unwrap();
        hub.ingest(&mut s, &online("mac", 1)).unwrap();
        hub.node_link_closed(reg, generation, false, 5, 5);
        hub.forget_node("mac", false, 6).unwrap();
        let chain = hub.helpers().chain_of("x", "agent-9", &[2; 16]);
        assert_eq!(
            (
                chain.root_node.as_str(),
                chain.root_agent.as_str(),
                chain.root_run.len(),
                chain.depth
            ),
            ("", "", 0, 1),
            "no root, the same depth"
        );
        assert!(
            !hub.helpers().awaits("y", "mac", &[8; 16]),
            "its waiting start is dropped"
        );
        // A helper it starts in turn stays out of any chain grant and one level deeper.
        hub.helpers()
            .carry("x", "agent-9", "z", &[9; 16], (chain, None), 7)
            .unwrap();
        hub.helpers().result("z", "x", &[9; 16], "agent-1", 8);
        hub.helpers()
            .agent_started("z", "agent-1", "x", "agent-9", (true, &[3; 16], "p"), 9);
        let next = hub.helpers().chain_of("z", "agent-1", &[3; 16]);
        assert_eq!((next.root_node.as_str(), next.depth), ("", 2));
    }

    #[test]
    fn a_client_that_joined_while_a_machine_was_forgotten_gets_its_records_when_it_comes_back() {
        // #535 review (Codex): a client that subscribed while the machine was hidden holds none of its folders or agents, and the
        // machine's return is only a `NodeLink`; it must be given a snapshot, not a replay.
        use agora_protocol::v1::CheckoutDiscovered;
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let checkout = Event {
            producer_id: "n1".into(),
            seq: 2,
            at_ms: 2,
            body: Some(Body::CheckoutDiscovered(CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: "n1".into(),
                project_id: "p".into(),
                path: "/repo".into(),
            })),
        };
        hub.ingest(&mut s, &checkout.encode_to_vec()).unwrap();
        hub.ingest(&mut s, &agent("n1", 3, "running")).unwrap();
        hub.node_link_closed(reg, generation, false, 4, 4);
        hub.forget_node("n1", false, 5).unwrap();

        // This client joins while the machine is hidden: its snapshot has none of it.
        let joined = hub.subscribe(None).unwrap();
        let (view, at) = joined.snapshot.clone().unwrap();
        let shown = crate::server::snapshot_of(&view, at);
        assert!(shown.nodes.is_empty() && shown.checkouts.is_empty() && shown.agents.is_empty());

        // The machine comes back: every live client is let go...
        let _back = hub.node_link_opened("n1", Vec::new(), 6).unwrap();
        assert!(
            joined.live.try_recv().is_err(),
            "a live client was kept: it would only hear NodeLink"
        );
        // ...and resuming from where it was gives a snapshot with the machine's folders and running agent, not a replay.
        let again = hub.subscribe(Some(at)).unwrap();
        assert!(again.backlog.is_empty());
        let (view, pos) = again.snapshot.expect("a snapshot");
        let shown = crate::server::snapshot_of(&view, pos);
        assert_eq!(shown.nodes.len(), 1);
        assert_eq!(shown.checkouts.len(), 1);
        assert_eq!(
            shown
                .agents
                .iter()
                .map(|a| a.agent_id.as_str())
                .collect::<Vec<_>>(),
            ["n1/running"]
        );
        // A client that resumes from after the return replays as usual.
        let after = hub.subscribe(Some(pos)).unwrap();
        assert!(after.snapshot.is_none());
        // The hub restarting keeps the rule: the rebuilt view knows where the machine came back (its `NodeLink { up }`, before the
        // link's published capabilities, ADR-0132).
        assert!(view.remembered_at > at && view.remembered_at <= pos);
        assert_eq!(
            View::rebuild(hub.store()).unwrap().0.remembered_at,
            view.remembered_at
        );
    }

    #[test]
    fn forgetting_with_refuse_return_revokes_the_machines_certificates() {
        let (hub, sup) = (hub(), support());
        let ca = crate::ca::Ca::generate("ca").unwrap();
        let (_, csr) = crate::ca::new_device_request().unwrap();
        let mut e = crate::enroll::Enrollment::new(hub.store());
        let code = e.create_code(1).unwrap();
        let issued = e.redeem(&ca, &code, "n1", &csr, 2).unwrap();
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.node_disconnected("n1", 3).unwrap();
        hub.forget_node("n1", true, 4).unwrap();
        assert!(!crate::enroll::Enrollment::new(hub.store())
            .is_active(&issued.serial_hex)
            .unwrap());
        let (view, _) = hub.view();
        assert!(view.nodes["n1"].forgotten);
    }

    #[test]
    fn a_new_subscriber_gets_a_snapshot_then_live_events() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let sub = hub.subscribe(None).unwrap();
        let (view, pos) = sub.snapshot.unwrap();
        assert_eq!((view.nodes.len(), pos), (1, 1));
        assert!(sub.backlog.is_empty());
        hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap();
        let live = sub.live.try_recv().unwrap();
        assert_eq!(live.pos, 2);
    }

    #[test]
    fn a_subscriber_too_far_behind_gets_a_snapshot_not_an_unbounded_replay() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        for i in 1..=6 {
            hub.ingest(&mut s, &agent("n1", i, &format!("a{i}")))
                .unwrap();
        }
        let head = hub.view().1;
        // Within the budget: the backlog, as before.
        let near = hub.subscribe_within(Some(head - 2), 2, usize::MAX).unwrap();
        assert!(near.snapshot.is_none());
        assert_eq!(near.backlog.all().unwrap().len(), 2);
        // More events behind than the budget: a snapshot at the head, nothing replayed.
        let far = hub.subscribe_within(Some(head - 3), 2, usize::MAX).unwrap();
        assert!(far.backlog.is_empty());
        let (view, pos) = far.snapshot.expect("a snapshot");
        assert_eq!(pos, head);
        assert_eq!(view.agents.len(), 6);
        // More bytes than the budget, though few events: a snapshot too.
        let heavy = hub.subscribe_within(Some(head - 2), 10, 1).unwrap();
        assert!(heavy.backlog.is_empty() && heavy.snapshot.is_some());
        // The snapshot/live boundary: the next event reaches the far subscriber live, once, right after the snapshot's position.
        hub.ingest(&mut s, &agent("n1", 7, "a7")).unwrap();
        let next = far.live.try_recv().unwrap();
        assert_eq!(next.pos, head + 1);
        assert!(far.live.try_recv().is_err());
    }

    #[test]
    fn a_client_away_for_more_than_the_replay_budget_resumes_from_a_snapshot() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let first = hub.view().1;
        let total = MAX_REPLAY_EVENTS + 1;
        for i in 1..=total {
            hub.ingest(&mut s, &agent("n1", i, "a")).unwrap();
        }
        let sub = hub.subscribe(Some(first)).unwrap();
        assert!(
            sub.backlog.is_empty(),
            "events are replayed over the budget"
        );
        assert_eq!(sub.snapshot.map(|(_, pos)| pos), Some(hub.view().1));
    }

    #[test]
    fn resubscribing_from_a_position_replays_only_what_was_missed() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        for i in 1..=5 {
            hub.ingest(&mut s, &agent("n1", i, &format!("a{i}")))
                .unwrap();
        }
        let sub = hub.subscribe(Some(3)).unwrap();
        assert!(sub.snapshot.is_none());
        assert_eq!(
            sub.backlog.map(|d| d.unwrap().pos).collect::<Vec<_>>(),
            [4, 5]
        );
        // At the head: nothing to replay.
        assert!(hub.subscribe(Some(5)).unwrap().backlog.is_empty());
        // Ahead of the log (a restored hub): a snapshot instead of a lie.
        assert!(hub.subscribe(Some(99)).unwrap().snapshot.is_some());
    }

    /// t-13514: the backlog is read a page at a time while it is sent, with new events coming in meanwhile. Every event reaches the
    /// subscriber once and in order: what was there at the subscription from the backlog, the rest live.
    #[test]
    fn events_that_arrive_while_a_backlog_is_read_come_after_it_once_and_in_order() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let missed = 3 * PAGE as u64 + 7;
        for i in 1..=missed {
            hub.ingest(&mut s, &agent("n1", i, "a")).unwrap();
        }
        let mut sub = hub.subscribe(Some(2)).unwrap();
        assert!(sub.snapshot.is_none() && !sub.backlog.is_empty());
        let mut got = Vec::new();
        let mut next = missed;
        for d in sub.backlog.by_ref() {
            got.push(d.unwrap().pos);
            // One before the first page's end, at it, after it, and so on: the pages never line up with what arrives.
            if got.len() % 83 == 0 {
                next += 1;
                hub.ingest(&mut s, &agent("n1", next, "a")).unwrap();
            }
        }
        assert!(next > missed && sub.backlog.is_empty());
        assert_eq!(got, (3..=missed).collect::<Vec<_>>(), "the backlog");
        while let Ok(d) = sub.live.try_recv() {
            got.push(d.pos);
        }
        assert_eq!(got, (3..=next).collect::<Vec<_>>(), "with the live end");
    }

    /// Reviewer notes on #629: a second open over the same store keeps the replay barrier (it is recomputed from the stored history,
    /// never remembered) and adds nothing; a client that resumes from beyond the log's end gets a snapshot, with or without the barrier.
    #[test]
    fn a_second_open_over_a_history_with_a_barrier_keeps_it_and_a_resume_beyond_the_end_is_healed()
    {
        use agora_protocol::v1::AgentForgotten;
        let path =
            std::env::temp_dir().join(format!("agora-hub-barrier-{}.db", std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
        let store = SqliteStore::open(&path).unwrap();
        let put = |producer: &str, seq: u64, body: Body| {
            let payload = Event {
                producer_id: producer.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec();
            store.append(producer, seq, seq, &payload).unwrap();
        };
        put(
            "n1",
            1,
            Body::NodeOnline(NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        );
        put(
            "n2",
            1,
            Body::NodeOnline(NodeOnline {
                node_id: "n2".into(),
                ..Default::default()
            }),
        );
        // A record stored before sessions refused cross-node facts: n2 forgetting n1's agent. Position 3 is the barrier.
        put(
            "n2",
            2,
            Body::AgentForgotten(AgentForgotten {
                agent_id: "n1/a".into(),
            }),
        );
        let first = Hub::open_at(store, 100).unwrap();
        let (first_view, first_end) = first.view();
        assert_eq!(first_view.distrusted_until, 3);
        assert!(first_end > 3, "opening recorded the machines offline");
        drop(first);

        let second = Hub::open_at(SqliteStore::open(&path).unwrap(), 200).unwrap();
        let (view, end) = second.view();
        assert_eq!(end, first_end, "opening again adds nothing");
        // A rebuild that meets a stored forged record puts the barrier at the end of the log it read (here the first open's end, which
        // includes the hub's own records of that open), so it only moves forward and never lets an older position replay.
        assert_eq!(
            view.distrusted_until, first_end,
            "recomputed from the history"
        );
        // At or before the barrier: a snapshot, however near the end.
        for after in [0, 1, 3, 4, end] {
            assert!(
                second.subscribe(Some(after)).unwrap().snapshot.is_some(),
                "after {after}"
            );
        }
        // Beyond the end: a snapshot, and the barrier does not turn that into a replay.
        for after in [end + 1, end + 1000, u64::MAX] {
            let sub = second.subscribe(Some(after)).unwrap();
            assert!(
                sub.snapshot.is_some() && sub.backlog.is_empty(),
                "after {after}"
            );
            assert_eq!(sub.snapshot.map(|(_, pos)| pos), Some(end));
        }
        drop(second);
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
    }

    #[test]
    fn a_slow_subscriber_is_dropped_and_does_not_stall_ingestion() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let slow = hub.subscribe(None).unwrap();
        let fast = hub.subscribe(None).unwrap();
        assert_eq!(hub.subscriber_count(), 2);
        let n = SUBSCRIBER_BUFFER as u64 + 10;
        for i in 1..=n {
            hub.ingest(&mut s, &agent("n1", i, &format!("a{i}")))
                .unwrap();
            // The fast one keeps up.
            while fast.live.try_recv().is_ok() {}
        }
        // The slow one was dropped (its queue overflowed); the fast one stayed.
        assert_eq!(hub.subscriber_count(), 1);
        let got = std::iter::from_fn(|| slow.live.try_recv().ok()).count();
        assert_eq!(got, SUBSCRIBER_BUFFER);
        assert_eq!(hub.view().1, n);
    }

    /// What the view shows that a fact from n2 naming n1 would change: n1's card and agent, or the machine n2's entry is listed on.
    fn shown(body: &Body, v: &View) -> String {
        match body {
            Body::NodeOnline(_) => format!("n1/a running={}", v.agents["n1/a"].running),
            Body::NodeOffline(_) => format!("n1 online={}", v.nodes["n1"].online),
            Body::NodeResources(_) => format!("n1 agents_running={}", v.nodes["n1"].agents_running),
            Body::CheckoutDiscovered(_) => format!("n2/c on machine {}", v.checkouts["n2/c"].0),
            Body::AgentStarted(_) => format!("n2/a on machine {}", v.agents["n2/a"].node_id),
            Body::TerminalOpened(_) => format!("n2/t on machine {}", v.terminals["n2/t"].node_id),
            Body::WorkspaceRegistered(_) => {
                format!("n2/w on machine {}", v.workspaces["n2/w"].node_id)
            }
            _ => String::new(),
        }
    }

    /// Threat model T19: a node speaks for itself only. n2 sends each fact that carries a node id naming n1: every one is refused
    /// and changes nothing (n1's agent keeps running, its card and presence stay, nothing of n2's is listed on n1). The same facts
    /// naming n2 itself are accepted.
    #[test]
    fn a_node_cannot_speak_for_another_node() {
        let sup = support();
        let at = |seq: u64, body: Body| {
            Event {
                producer_id: "n2".into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let fresh = || {
            let hub = hub();
            let mut n1 = open_session(&hub, &sup, "n1");
            hub.ingest(&mut n1, &online("n1", 1)).unwrap();
            hub.ingest(&mut n1, &agent("n1", 2, "a")).unwrap();
            let mut n2 = open_session(&hub, &sup, "n2");
            hub.ingest(&mut n2, &online("n2", 1)).unwrap();
            drop((n1, n2));
            hub
        };
        let mut accepted = Vec::new();
        for body in crate::session::tests::naming("n1") {
            let hub = fresh();
            let mut n2 = open_session(&hub, &sup, "n2");
            let before = hub.view();
            match hub.ingest(&mut n2, &at(2, body.clone())) {
                Err(SessionError::Protocol(e)) => {
                    assert_eq!(e.code.as_str(), "protocol.invalid_message");
                    assert_eq!(hub.view(), before);
                    assert_eq!(hub.store().acked("n2").unwrap(), 1);
                }
                got => accepted.push(format!("{got:?}: {}", shown(&body, &hub.view().0))),
            }
        }
        assert!(accepted.is_empty(), "accepted naming n1: {accepted:#?}");
        // Control: the same facts naming the sender are its own word.
        for body in crate::session::tests::naming("n2") {
            let hub = fresh();
            let mut n2 = open_session(&hub, &sup, "n2");
            assert!(matches!(
                hub.ingest(&mut n2, &at(2, body)),
                Ok(Ingest::Applied { .. })
            ));
        }
    }

    /// ADR-0073, ADR-0053: forgetting a machine or an agent is the hub's own fact. A node that sends one about another machine or its
    /// agent is refused, and that agent stays listed and running.
    #[test]
    fn a_node_cannot_forget_another_machine_or_its_agent() {
        let sup = support();
        let mut accepted = Vec::new();
        for body in [
            Body::NodeForgotten(agora_protocol::v1::NodeForgotten {
                node_id: "n1".into(),
                refused_return: true,
            }),
            Body::AgentForgotten(agora_protocol::v1::AgentForgotten {
                agent_id: "n1/a".into(),
            }),
        ] {
            let hub = hub();
            let mut n1 = open_session(&hub, &sup, "n1");
            hub.ingest(&mut n1, &online("n1", 1)).unwrap();
            hub.ingest(&mut n1, &agent("n1", 2, "a")).unwrap();
            let mut n2 = open_session(&hub, &sup, "n2");
            hub.ingest(&mut n2, &online("n2", 1)).unwrap();
            let before = hub.view();
            let forget = Event {
                producer_id: "n2".into(),
                seq: 2,
                at_ms: 2,
                body: Some(body.clone()),
            }
            .encode_to_vec();
            match hub.ingest(&mut n2, &forget) {
                Err(SessionError::Protocol(e)) => {
                    assert_eq!(e.code.as_str(), "protocol.invalid_message");
                    assert_eq!(hub.view(), before);
                    assert_eq!(hub.store().acked("n2").unwrap(), 1);
                }
                got => {
                    let (v, _) = hub.view();
                    let (n, a) = (&v.nodes["n1"], &v.agents["n1/a"]);
                    accepted.push(format!(
                        "{body:?} {got:?}: n1 forgotten={}, n1/a forgotten={} running={}",
                        n.forgotten, a.forgotten, a.running
                    ));
                }
            }
        }
        assert!(accepted.is_empty(), "accepted: {accepted:#?}");
    }

    #[test]
    fn a_dropped_connection_is_recorded_as_a_hub_event_and_survives_restart() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let sub = hub.subscribe(None).unwrap();
        hub.node_disconnected("n1", 50).unwrap();
        assert!(!hub.view().0.nodes["n1"].online);
        let d = sub.live.try_recv().unwrap();
        assert_eq!(d.event.producer_id, RESERVED_HUB_ID);
        // A second drop gets the next hub seq, and the log stays contiguous for producer "hub".
        hub.node_disconnected("n1", 60).unwrap();
        assert_eq!(hub.store().acked(RESERVED_HUB_ID).unwrap(), 2);
        // Reopening on the same store rebuilds the same view and continues the hub's numbering.
        let live_view = hub.view();
        let store = SqliteStore::open_in_memory().unwrap();
        for e in hub.store().events_after(0, 100).unwrap() {
            store
                .append(&e.producer, e.seq, e.at_ms, &e.payload)
                .unwrap();
        }
        let again = Hub::open(store).unwrap();
        assert_eq!(again.view(), live_view);
        again.node_disconnected("n1", 70).unwrap();
        assert_eq!(again.store().acked(RESERVED_HUB_ID).unwrap(), 3);
    }

    /// ADR-0073 Amendment A (t-6196): the owner names a machine without changing its id; the name is checked, kept by the view and
    /// in a new hub on the same store, cleared, and dropped with the machine when it is forgotten.
    #[test]
    fn the_owner_names_a_machine_and_forgetting_it_drops_the_name() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let sup = support();
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let name = |hub: &Hub| hub.view().0.nodes.get("n1").map(|n| n.display_name.clone());
        hub.rename_node("n1", "  Build server ", 10).unwrap();
        assert_eq!(name(&hub).as_deref(), Some("Build server"));
        let seq = hub.view().1;
        // The same name again writes nothing.
        hub.rename_node("n1", "Build server", 11).unwrap();
        assert_eq!(hub.view().1, seq);
        for bad in ["a\u{7}b", "x\u{200b}y", &"n".repeat(65)] {
            let e = hub.rename_node("n1", bad, 12).unwrap_err();
            assert_eq!(
                e.code,
                agora_protocol::ErrorCode::ProtocolInvalidMessage,
                "{bad:?}"
            );
            assert!(
                format!("{:?}", e.params).contains("display_name"),
                "{bad:?}"
            );
        }
        assert_eq!(
            hub.rename_node("n9", "x", 12).unwrap_err().code,
            agora_protocol::ErrorCode::NodeUnknown
        );
        assert!(hub.rename_node("n1", &"ü".repeat(64), 13).is_ok());
        hub.rename_node("n1", "", 14).unwrap();
        assert_eq!(name(&hub).as_deref(), Some(""));
        hub.rename_node("n1", "Studio", 15).unwrap();
        let rebuilt = crate::projection::View::rebuild(hub.store()).unwrap().0;
        assert_eq!(
            rebuilt.nodes.get("n1").map(|n| n.display_name.as_str()),
            Some("Studio")
        );
        // Forgotten: the name goes with it, and a forgotten machine cannot be named.
        hub.node_disconnected("n1", 20).unwrap();
        hub.forget_node("n1", false, 21).unwrap();
        assert_eq!(name(&hub).as_deref(), Some(""));
        assert_eq!(
            hub.rename_node("n1", "x", 22).unwrap_err().code,
            agora_protocol::ErrorCode::NodeUnknown
        );
    }

    /// ADR-0070: right after the hub opens no connection exists, so a node the log leaves online (the hub was killed with its
    /// connection open, or only an old `NodeOnline` says so) is recorded offline, once, with "last seen" from the log.
    #[test]
    fn opening_the_hub_records_nodes_the_log_leaves_online_as_offline_once() {
        use agora_protocol::v1::NodeResources;
        let store = SqliteStore::open_in_memory().unwrap();
        let put = |producer: &str, seq: u64, at_ms: u64, body: Body| {
            let e = Event {
                producer_id: producer.into(),
                seq,
                at_ms,
                body: Some(body),
            };
            store
                .append(producer, seq, at_ms, &e.encode_to_vec())
                .unwrap();
        };
        let link = |node: &str, up: bool, reason: NodeLinkReason, generation, heard| {
            Body::NodeLink(NodeLink {
                node_id: node.into(),
                up,
                reason: reason as i32,
                generation,
                last_heard_ms: heard,
            })
        };
        let started = |node: &str| {
            Body::NodeOnline(NodeOnline {
                missing_projects: Vec::new(),
                root_step_build: String::new(),
                root_step_command: String::new(),
                agent_namespaces: String::new(),
                agent_namespaces_fix: String::new(),
                release_target: String::new(),
                update_channel: String::new(),
                update_auto: String::new(),
                update_auto_off: String::new(),
                process_run_id: String::new(),
                node_id: node.into(),
                hostname: "h".into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
                confinement_sockets: String::new(),
                confinement_offline: String::new(),
            })
        };
        // "up": its connection (generation 2) was open when the hub was killed; it was last heard at 500.
        put("up", 1, 10, started("up"));
        put(
            "hub",
            1,
            11,
            link("up", true, NodeLinkReason::Opened, 1, 11),
        );
        put(
            "hub",
            2,
            20,
            link("up", false, NodeLinkReason::Closed, 1, 19),
        );
        put(
            "hub",
            3,
            30,
            link("up", true, NodeLinkReason::Opened, 2, 30),
        );
        put(
            "up",
            2,
            500,
            Body::NodeResources(NodeResources {
                node_id: "up".into(),
                ..NodeResources::default()
            }),
        );
        // "down": its last fact is offline already.
        put("down", 1, 40, started("down"));
        put(
            "hub",
            4,
            41,
            link("down", true, NodeLinkReason::Opened, 1, 41),
        );
        put(
            "hub",
            5,
            60,
            link("down", false, NodeLinkReason::Silent, 1, 45),
        );
        // "old": seen only through a `NodeOnline` from before ADR-0070.
        put("old", 1, 70, started("old"));
        let before = store.events_after(0, 100).unwrap().len();

        let hub = Hub::open_at(store, 9_000).unwrap();
        let (view, _) = hub.view();
        for (node, seen) in [("up", 500), ("down", 45), ("old", 70)] {
            assert!(!view.nodes[node].online, "{node} is offline");
            assert_eq!(view.nodes[node].last_event_ms, seen, "{node} last seen");
        }
        let added: Vec<Event> = hub
            .store()
            .events_after(0, 100)
            .unwrap()
            .iter()
            .skip(before)
            .filter_map(decode)
            .map(|d| Arc::unwrap_or_clone(d.event))
            .collect();
        assert!(added
            .iter()
            .all(|e| e.producer_id == RESERVED_HUB_ID && e.at_ms == 9_000));
        // The hub's numbering continues where the log left it.
        assert_eq!(
            added.iter().map(|e| e.seq).collect::<Vec<_>>(),
            [6, 7, 8, 9]
        );
        let mut facts: Vec<(String, Option<(u64, u64)>)> = added
            .into_iter()
            .map(|e| match e.body {
                Some(Body::NodeOffline(o)) => (o.node_id, None),
                Some(Body::NodeLink(l)) => {
                    assert!(!l.up);
                    assert_eq!(l.reason, NodeLinkReason::Closed as i32);
                    (l.node_id, Some((l.generation, l.last_heard_ms)))
                }
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        facts.sort();
        assert_eq!(
            facts,
            [
                ("old".to_string(), None),
                ("old".to_string(), Some((0, 70))),
                ("up".to_string(), None),
                ("up".to_string(), Some((2, 500))),
            ]
        );
        // A rebuilt view agrees with the live one, and opening again records nothing.
        let live = hub.view();
        let store = SqliteStore::open_in_memory().unwrap();
        for e in hub.store().events_after(0, 100).unwrap() {
            store
                .append(&e.producer, e.seq, e.at_ms, &e.payload)
                .unwrap();
        }
        let again = Hub::open_at(store, 10_000).unwrap();
        assert_eq!(again.view(), live);
        assert_eq!(again.store().acked(RESERVED_HUB_ID).unwrap(), 9);
        // The next connection of "up" is a newer generation and brings it back online.
        let (_reg, _cmds, generation) = again.node_link_opened("up", Vec::new(), 10_001).unwrap();
        assert_eq!(generation, 3);
        assert!(again.view().0.nodes["up"].online);
    }

    #[test]
    fn concurrent_nodes_and_subscribers_see_every_event_once_in_order() {
        let hub = std::sync::Arc::new(hub());
        let sup = support();
        let per_node = 200u64;
        // A subscriber joins while ingestion is already running.
        let writers: Vec<_> = (0..3)
            .map(|n| {
                let hub = hub.clone();
                let sup = sup.clone();
                std::thread::spawn(move || {
                    let node = format!("n{n}");
                    let mut s = open_session(&hub, &sup, &node);
                    for i in 1..=per_node {
                        hub.ingest(&mut s, &agent(&node, i, &format!("a{i}")))
                            .unwrap();
                    }
                })
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let sub = hub.subscribe(None).unwrap();
        let (_, snap_pos) = sub.snapshot.clone().unwrap();
        for w in writers {
            w.join().unwrap();
        }
        let positions: Vec<u64> = std::iter::from_fn(|| sub.live.try_recv().ok())
            .map(|d| d.pos)
            .collect();
        // Live events continue exactly after the snapshot, one by one, through the end of the log.
        let total = 3 * per_node;
        assert_eq!(positions, (snap_pos + 1..=total).collect::<Vec<_>>());
    }

    #[test]
    fn nodes_cannot_take_the_hub_producer_id() {
        let ca = crate::ca::Ca::generate("ca").unwrap();
        let (_, csr) = crate::ca::new_device_request().unwrap();
        assert!(ca.issue_node(RESERVED_HUB_ID, &csr).is_err());
    }

    #[test]
    fn ingest_publishes_bounded_quota_timestamp_matching_store() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let sup = Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let mut session = open_session(&hub, &sup, "n1");
        let ev = Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 0,
            body: Some(Body::AgentQuotaObserved(
                agora_protocol::v1::AgentQuotaObserved {
                    node_id: "n1".into(),
                    tool: "claude".into(),
                    window: "5h".into(),
                    observed_at_ms: u64::MAX - 1,
                    used_percent: 20,
                    ..Default::default()
                },
            )),
        };
        hub.ingest(&mut session, &ev.encode_to_vec()).unwrap();
        let key = ("n1".to_string(), "claude".to_string(), "5h".to_string());
        let live_ts = hub.view().0.quota[&key].observed_at_ms;
        let rebuilt_ts = crate::projection::View::rebuild(hub.store())
            .unwrap()
            .0
            .quota[&key]
            .observed_at_ms;
        assert_eq!(live_ts, rebuilt_ts);
        assert!(live_ts < u64::MAX - 1);
    }

    /// ADR-0156 slice 2 (t-2870): a route reading taken on a link that agreed `usage.quota_routes.v1` is a row of the live view, the
    /// same row a rebuild from the log gives (time bounded, no percent).
    #[test]
    fn a_route_reading_is_the_same_row_live_and_rebuilt() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let routes = agora_protocol::handshake::QUOTA_ROUTES_V1;
        let sup = Support {
            generations: vec![1],
            capabilities: vec![routes.into()],
            required: vec![],
        };
        let mut session = NodeSession::new(hub.store(), "n1", &sup);
        session
            .hello(
                &Hello {
                    capabilities: vec![routes.into()],
                    ..hello()
                },
                0,
            )
            .unwrap();
        session.resume(&Resume::default()).unwrap();
        let ev = Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 0,
            body: Some(Body::QuotaRouteObserved(
                agora_protocol::v1::QuotaRouteObserved {
                    route: "team-max".into(),
                    kind: "claude-code".into(),
                    window: "five_hour".into(),
                    level: "critical".into(),
                    percent: Some(96),
                    resets_at_ms: u64::MAX - 1,
                    observed_at_ms: u64::MAX - 1,
                    attribution: "run".into(),
                    source: "statusline".into(),
                },
            )),
        };
        hub.ingest(&mut session, &ev.encode_to_vec()).unwrap();
        let live = hub.view().0.quota_routes;
        let rebuilt = crate::projection::View::rebuild(hub.store())
            .unwrap()
            .0
            .quota_routes;
        assert_eq!(live.len(), 1);
        assert_eq!(live, rebuilt);
        let row = live.values().next().unwrap();
        assert!(row.observed_at_ms < u64::MAX - 1);
        assert_eq!((row.level.as_str(), row.percent), ("critical", None));
    }

    const ROOT_0115: &str = "db6f7d0123456789abcdef0123456789abcdef01";

    /// ADR-0115: an older node's checkout and agent in `project` (in whatever case it spells it).
    fn in_project(node: &str, seq: u64, project: &str) -> Vec<Vec<u8>> {
        let ev = |seq: u64, body: Body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        vec![
            ev(
                seq,
                Body::CheckoutDiscovered(agora_protocol::v1::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    project_id: project.into(),
                    path: "/src/agora".into(),
                }),
            ),
            ev(
                seq + 1,
                Body::AgentStarted(AgentStarted {
                    agent_id: "a".into(),
                    project_id: project.into(),
                    node_id: node.into(),
                    worktree_id: "w".into(),
                    kind: "shell".into(),
                    level: 2,
                    ..Default::default()
                }),
            ),
        ]
    }

    fn board_call_0115(project: &str, tool: &str, args: &str) -> agora_protocol::v1::BoardCall {
        agora_protocol::v1::BoardCall {
            from_agent: "a".into(),
            project_id: project.into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        }
    }

    /// ADR-0115: `old` (an older node, its clone's remote `…/example/Project`) and `new` (a newer node, which folds `…/example/project`).
    fn two_spellings(hub: &Hub) -> (String, String) {
        two_spellings_of(
            hub,
            format!("github.com/example/Project#{ROOT_0115}"),
            format!("github.com/example/project#{ROOT_0115}"),
        )
    }

    /// [`two_spellings`] with node `old` naming the project `old` and node `new` naming it `folded`.
    fn two_spellings_of(hub: &Hub, old: String, folded: String) -> (String, String) {
        let sup = support();
        for (node, project) in [("old", &old), ("new", &folded)] {
            let mut s = open_session(hub, &sup, node);
            hub.ingest(&mut s, &online(node, 1)).unwrap();
            for ev in in_project(node, 2, project) {
                hub.ingest(&mut s, &ev).unwrap();
            }
        }
        (old, folded)
    }

    /// ADR-0115: a node that spells a GitHub repository in another case is in the same project as one that spells it folded, in the
    /// hub's view, its rebuilt view, board membership and the board; a command about the project reaches each in its own spelling.
    /// t-6665 (the t-6181 audit's unproven line): a shared project's flow can never be kept under an unfolded spelling. A statement
    /// signed with the older node's `…/Agora#…` is the hub's (the hub folds before it looks for the board) and is refused for its
    /// `project_id`, so no node is ever sent a statement whose spelling the folded `FlowCheckRun.project_id` would not match
    /// (`flow.stale_version`). The same statement with the folded spelling is taken.
    #[test]
    fn a_shared_flow_signed_with_an_unfolded_project_id_is_refused_and_the_folded_one_is_taken() {
        use agora_protocol::v1 as v;
        let (hub, path) = hub_on_file("t6665-unfolded-flow");
        let (old, folded) = two_spellings(&hub);
        hub.board_join_settled("old", &folded);
        hub.board_join_settled("new", &folded);
        let real = crate::server::now_ms();
        let now = real + crate::board::JOIN_WAIT_MS + 100;
        let made = hub.board_call("old", &board_call_0115(&old, "task_list", "{}"), now);
        assert!(
            matches!(
                made.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            made.verdict
        );
        assert!(
            hub.boards.has(&folded),
            "the shared board is keyed by the folded id"
        );
        let key = crate::devices::tests::Key::new();
        crate::devices::Devices::new(hub.store())
            .register("owner", &key.register("d1", "phone", real), real)
            .unwrap();
        let flow = b"format = 1\nname = \"lead-dev\"\nslots = [\"developer\"]\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give-developer\"\n\n\
            [[steps]]\nid = \"give-developer\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"wait-developer\"\n\n\
            [[steps]]\nid = \"wait-developer\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tell-leader\"\n\n\
            [[steps]]\nid = \"tell-leader\"\nkind = \"message\"\nto = \"leader\"\ntext = \"Done.\"\nnext = \"take\"\n"
            .to_vec();
        let signed = |project: &str| {
            let mut s = v::FlowStatement {
                project_id: project.into(),
                name: "lead-dev".into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow: flow.clone(),
                bindings: vec![v::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(v::flow_role_binding::To::Role(
                        v::TeamRole::Developer as i32,
                    )),
                }],
                budget: None,
                include_skip_permissions: false,
                team_version: 1,
                issued_at_ms: real,
                expires_at_ms: real + 60 * 60 * 1000,
                nonce: "0123456789abcdef0123456789abcdef".into(),
                signer_device_id: "d1".into(),
                signature: Vec::new(),
                replaces_flow_sha256: Vec::new(),
            };
            s.signature = key.sign(&agora_protocol::flow::message_of(&s));
            s
        };
        let enable = |project: &str| v::CommandRequest {
            command: Some(v::command_request::Command::FlowEnable(v::FlowEnable {
                statement: Some(signed(project)),
                expected_team_version: 0,
            })),
            ..Default::default()
        };
        // The older spelling is still the shared board's: it is not handed to a machine, and the hub refuses it.
        assert!(hub.names_a_shared_flow(&enable(&old)));
        let refusal = hub
            .shared_flow_command(&enable(&old), "owner", now)
            .expect("the hub answers")
            .expect_err("refused");
        assert_eq!(
            refusal.code,
            agora_protocol::ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(
            refusal.params.get("field"),
            Some(&agora_protocol::ParamValue::Str("project_id".into()))
        );
        let recorded = |hub: &Hub| {
            hub.store()
                .events_after(0, 1000)
                .unwrap()
                .iter()
                .filter(|r| {
                    matches!(
                        Event::decode(r.payload.as_slice()).unwrap().body,
                        Some(Body::FlowChanged(_))
                    )
                })
                .count()
        };
        assert_eq!(recorded(&hub), 0, "a refusal records nothing");
        // Control: the folded spelling, as the window signs it, passes the same checks and is kept.
        let info = hub
            .shared_flow_command(&enable(&folded), "owner", now)
            .expect("the hub answers")
            .expect("taken");
        assert_eq!(info.state, v::FlowState::Enabled as i32);
        assert_eq!(recorded(&hub), 1);
        remove_db(&path);
    }

    /// ADR-0189 decision 5: a node that still names a moved repository by its old id (a release before the table) is in one project
    /// with a node that names it by the new one: in the view, the rebuilt view, board membership and the board; a command about the
    /// project reaches each node in its own spelling.
    #[test]
    fn an_older_nodes_moved_project_id_is_one_project_with_a_newer_nodes() {
        let (hub, path) = hub_on_file("adr0189-one-project");
        let (old, folded) = two_spellings_of(
            &hub,
            format!("github.com/ersinkoc/agora#{ROOT_0115}"),
            format!("github.com/agorawing/agora#{ROOT_0115}"),
        );
        let check = |view: &View| {
            assert_eq!(view.checkouts["old/c"].1, folded);
            assert_eq!(view.checkouts["new/c"].1, folded);
            assert_eq!(view.agents["old/a"].project_id, folded);
            assert_eq!(view.agents["new/a"].project_id, folded);
            assert_eq!(crate::board::nodes_with(view, &folded), ["new", "old"]);
            assert!(crate::board::nodes_with(view, &old).is_empty());
            assert_eq!(view.spelled_for("old", &folded), old);
            assert_eq!(view.spelled_for("new", &folded), folded);
        };
        check(&hub.view().0);
        check(&View::rebuild(hub.store()).unwrap().0);
        let mut asked = hub.board_membership(4);
        asked.sort();
        assert_eq!(
            asked,
            [
                ("new".to_string(), folded.clone()),
                ("old".to_string(), folded.clone())
            ]
        );
        hub.board_join_settled("old", &folded);
        hub.board_join_settled("new", &folded);
        let made = hub.board_call(
            "old",
            &board_call_0115(&old, "task_create", r#"{"title":"ship it"}"#),
            5,
        );
        assert!(
            matches!(
                made.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            made.verdict
        );
        match hub
            .board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6)
            .verdict
        {
            crate::board::Verdict::Done { result, .. } => {
                assert!(result.to_string().contains("ship it"), "{result}");
            }
            other => panic!("{other:?}"),
        }
        assert!(hub.view().0.tasks.values().all(|t| t.project_id == folded));
        let join = |node: &str| match hub
            .spelled_for(
                node,
                agora_protocol::v1::CommandRequest {
                    command: Some(agora_protocol::v1::command_request::Command::BoardJoin(
                        agora_protocol::v1::BoardJoin {
                            project_id: folded.clone(),
                        },
                    )),
                    ..Default::default()
                },
            )
            .command
        {
            Some(agora_protocol::v1::command_request::Command::BoardJoin(j)) => j.project_id,
            other => panic!("{other:?}"),
        };
        assert_eq!(join("old"), old);
        assert_eq!(join("new"), folded);
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn an_older_nodes_cased_project_id_is_one_project_with_a_newer_nodes() {
        let (hub, path) = hub_on_file("adr0115-one-project");
        let (old, folded) = two_spellings(&hub);
        let check = |view: &View| {
            assert_eq!(view.checkouts["old/c"].1, folded);
            assert_eq!(view.checkouts["new/c"].1, folded);
            assert_eq!(view.agents["old/a"].project_id, folded);
            assert_eq!(view.agents["new/a"].project_id, folded);
            assert_eq!(crate::board::nodes_with(view, &folded), ["new", "old"]);
            assert!(crate::board::nodes_with(view, &old).is_empty());
            assert_eq!(view.spelled_for("old", &folded), old);
            assert_eq!(view.spelled_for("new", &folded), folded);
        };
        check(&hub.view().0);
        check(&View::rebuild(hub.store()).unwrap().0);
        // One shared project: both nodes are asked to join it, by its folded id.
        let mut asked = hub.board_membership(4);
        asked.sort();
        assert_eq!(
            asked,
            [
                ("new".to_string(), folded.clone()),
                ("old".to_string(), folded.clone())
            ]
        );
        hub.board_join_settled("old", &folded);
        hub.board_join_settled("new", &folded);
        // The older node's board call names the project in its case; the newer node sees the task it made.
        let made = hub.board_call(
            "old",
            &board_call_0115(&old, "task_create", r#"{"title":"ship it"}"#),
            5,
        );
        assert!(
            matches!(
                made.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            made.verdict
        );
        let listed = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        match listed.verdict {
            crate::board::Verdict::Done { result, .. } => {
                assert!(result.to_string().contains("ship it"), "{result}");
            }
            other => panic!("{other:?}"),
        }
        let view = hub.view().0;
        assert!(view.tasks.values().all(|t| t.project_id == folded));
        assert!(!view.tasks.is_empty());
        // A command about the project, as a window sends it (folded), reaches each node in its own spelling.
        let dispatch = |node: &str| {
            let req = agora_protocol::v1::CommandRequest {
                command: Some(agora_protocol::v1::command_request::Command::TaskDispatch(
                    agora_protocol::v1::TaskDispatch {
                        leader_transfer: None,
                        flow_give: None,
                        leader_give: None,
                        replace_claim_revision: 0,
                        local_board_node_id: String::new(),
                        project_id: folded.clone(),
                        task_id: "t".into(),
                        agent_id: "a".into(),
                        by_user: String::new(),
                        dispatch_ref: Vec::new(),
                    },
                )),
                ..Default::default()
            };
            match hub.spelled_for(node, req).command {
                Some(agora_protocol::v1::command_request::Command::TaskDispatch(d)) => d.project_id,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(dispatch("old"), old);
        assert_eq!(dispatch("new"), folded);
        let join = hub.spelled_for(
            "old",
            agora_protocol::v1::CommandRequest {
                command: Some(agora_protocol::v1::command_request::Command::BoardJoin(
                    agora_protocol::v1::BoardJoin {
                        project_id: folded.clone(),
                    },
                )),
                ..Default::default()
            },
        );
        assert!(matches!(
            join.command,
            Some(agora_protocol::v1::command_request::Command::BoardJoin(j)) if j.project_id == old
        ));
        // ADR-0170 (t-5861 step 3): a carried start's asker's project, for a start grant the target keeps under its own spelling.
        let carried = hub.spelled_for(
            "old",
            agora_protocol::v1::CommandRequest {
                command: Some(agora_protocol::v1::command_request::Command::HelperStart(
                    agora_protocol::v1::HelperStart {
                        from_project_id: folded.clone(),
                        ..Default::default()
                    },
                )),
                ..Default::default()
            },
        );
        assert!(matches!(
            carried.command,
            Some(agora_protocol::v1::command_request::Command::HelperStart(h)) if h.from_project_id == old
        ));
        // Stored events keep what the node sent.
        let stored = hub.store().events_after(0, 100).unwrap();
        assert!(stored.iter().any(|stored| {
            Event::decode(stored.payload.as_slice()).is_ok_and(
                |e| matches!(e.body, Some(Body::CheckoutDiscovered(c)) if c.project_id == old),
            )
        }));
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0115: once the older node updates and reports the folded id, the hub forgets its old spelling; a node that never spelled
    /// it otherwise is sent the id as given, and another host keeps its case (two projects).
    #[test]
    fn a_node_that_updates_is_sent_the_folded_id_and_other_hosts_keep_their_case() {
        let hub = hub();
        let (_, folded) = two_spellings(&hub);
        let sup = support();
        let mut s = open_session(&hub, &sup, "old");
        for ev in in_project("old", 4, &folded) {
            hub.ingest(&mut s, &ev).unwrap();
        }
        assert_eq!(hub.view().0.spelled_for("old", &folded), folded);
        assert!(hub.view().0.spellings.is_empty());
        let mut s = open_session(&hub, &sup, "self-hosted");
        hub.ingest(&mut s, &online("self-hosted", 1)).unwrap();
        for ev in in_project(
            "self-hosted",
            2,
            &format!("git.example.org/O/R#{ROOT_0115}"),
        ) {
            hub.ingest(&mut s, &ev).unwrap();
        }
        let view = hub.view().0;
        assert_eq!(
            view.checkouts["self-hosted/c"].1,
            format!("git.example.org/O/R#{ROOT_0115}")
        );
        assert!(
            crate::board::nodes_with(&view, &format!("git.example.org/o/r#{ROOT_0115}")).is_empty()
        );
    }

    /// ADR-0115: a board an older hub stored under the project's spelling in another case is the folded project's board after the
    /// update, and is stored again under the folded id (the old record stays for a downgrade).
    #[test]
    fn a_board_stored_under_an_older_spelling_is_found() {
        let (hub, path) = hub_on_file("adr0115-old-board");
        let (old, folded) = two_spellings(&hub);
        hub.store()
            .set_setting(
                &format!("board.{old}"),
                br#"{"next": 2, "tasks": [{"id": "t-1", "title": "kept from before", "detail": "", "depends_on": [], "done": false, "owner": null, "summary": ""}], "leases": []}"#,
            )
            .unwrap();
        hub.board_join_settled("old", &folded);
        hub.board_join_settled("new", &folded);
        let listed = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        match listed.verdict {
            crate::board::Verdict::Done { result, .. } => {
                assert!(result.to_string().contains("kept from before"), "{result}");
            }
            other => panic!("{other:?}"),
        }
        let again = hub
            .store()
            .setting(&format!("board.{folded}"))
            .unwrap()
            .unwrap();
        assert!(String::from_utf8_lossy(&again).contains("kept from before"));
        assert!(hub
            .store()
            .setting(&format!("board.{old}"))
            .unwrap()
            .is_some());
        drop(hub);
        remove_db(&path);
    }

    /// t-19456: a damaged folded board alongside a readable legacy spelling must still be refused as unavailable (not replaced by the legacy board).
    #[test]
    fn t19456_damaged_folded_board_with_legacy_spelling_is_unavailable() {
        let (hub, path) = hub_on_file("t19456-bad-folded");
        let (old, folded) = two_spellings(&hub);
        hub.store()
            .set_setting(&format!("board.{folded}"), b"{not-json")
            .unwrap();
        hub.store()
            .set_setting(
                &format!("board.{old}"),
                br#"{"next": 2, "tasks": [{"id": "t-1", "title": "legacy only", "detail": "", "depends_on": [], "done": false, "owner": null, "summary": ""}], "leases": []}"#,
            )
            .unwrap();
        hub.board_join_settled("old", &folded);
        hub.board_join_settled("new", &folded);
        let listed = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        assert!(
            matches!(
                listed.verdict,
                crate::board::Verdict::Invalid(ref e) if e.code == agora_protocol::ErrorCode::BoardUnavailable
            ),
            "{:?}",
            listed.verdict
        );
        assert!(!hub.boards.has(&folded));
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0115: an older hub kept a board per spelling. Every one is merged into the folded project's board once (an id taken twice
    /// gets a new one, its dependency follows), stored under the folded id, and a restarted hub does not add them again.
    #[test]
    fn every_board_stored_under_an_older_spelling_is_merged_once() {
        let (hub, path) = hub_on_file("adr0115-many-boards");
        let (old, folded) = two_spellings(&hub);
        let upper = format!("github.com/EXAMPLE/PROJECT#{ROOT_0115}");
        let sup = support();
        let mut s = open_session(&hub, &sup, "older");
        hub.ingest(&mut s, &online("older", 1)).unwrap();
        for ev in in_project("older", 2, &upper) {
            hub.ingest(&mut s, &ev).unwrap();
        }
        let task = |id: &str, title: &str, deps: &[&str]| serde_json::json!({"id": id, "title": title, "detail": "", "depends_on": deps, "done": false, "owner": null, "summary": ""});
        let board = |tasks: Vec<serde_json::Value>| {
            serde_json::json!({"next": 3, "tasks": tasks, "leases": []}).to_string()
        };
        let put = |spelling: &str, text: String| {
            hub.store()
                .set_setting(&format!("board.{spelling}"), text.as_bytes())
                .unwrap();
        };
        put(&folded, board(vec![task("t-1", "folded one", &[])]));
        put(&old, board(vec![task("t-1", "cased one", &[])]));
        put(
            &upper,
            board(vec![
                task("t-1", "upper one", &[]),
                task("t-2", "upper two", &["t-1"]),
            ]),
        );
        for n in ["old", "new", "older"] {
            hub.board_join_settled(n, &folded);
        }
        let list = |hub: &Hub| -> serde_json::Value {
            match hub
                .board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6)
                .verdict
            {
                crate::board::Verdict::Done { result, .. } => {
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap_or("null"))
                        .unwrap()
                }
                other => panic!("{other:?}"),
            }
        };
        let titles = |v: &serde_json::Value| -> Vec<String> {
            let mut t: Vec<String> = v
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["title"].as_str().unwrap().to_string())
                .collect();
            t.sort();
            t
        };
        let first = list(&hub);
        assert_eq!(
            titles(&first),
            ["cased one", "folded one", "upper one", "upper two"],
            "{first}"
        );
        let ids: std::collections::BTreeSet<&str> = first
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["task_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), 4, "{first}");
        let two = first
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == "upper two")
            .unwrap();
        let one = first
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == "upper one")
            .unwrap();
        assert_eq!(two["depends_on"][0], one["task_id"], "{first}");
        assert!(hub
            .store()
            .setting(&format!("board.{old}"))
            .unwrap()
            .is_some());
        drop(hub);
        // Restarted: the merged board is read back under the folded id, and the older ones are not added again.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let mut links = Vec::new();
        for n in ["old", "new", "older"] {
            links.push(hub.node_link_opened(n, Vec::new(), 7).unwrap());
            hub.board_join_settled(n, &folded);
        }
        let again = list(&hub);
        assert_eq!(titles(&again), titles(&first), "{again}");
        drop(hub);
        remove_db(&path);
    }

    /// F1821 (ADR-0115): an older hub stored a board under each spelling it saw, and recorded each with its own `TaskChanged`. Every
    /// one is merged, not only the spelling it named last: a spelling no node reports any more is found by the hub's own records.
    #[test]
    fn every_spelling_the_older_hub_recorded_is_merged() {
        use crate::store::EventStore;
        let (hub, path) = hub_on_file("f1821-hub-spellings");
        let (_, folded) = two_spellings(&hub);
        // Spellings no node reports now: only the older hub's own board facts name them, the second one last.
        let first = format!("github.com/Example/project#{ROOT_0115}");
        let last = format!("github.com/EXAMPLE/PROJECT#{ROOT_0115}");
        let mut seq = hub.store().acked(RESERVED_HUB_ID).unwrap();
        for (project, task) in [(&first, "t-first"), (&last, "t-last")] {
            seq += 1;
            let e = Event {
                producer_id: RESERVED_HUB_ID.into(),
                seq,
                at_ms: seq,
                body: Some(Body::TaskChanged(agora_protocol::v1::TaskChanged {
                    task_id: task.into(),
                    project_id: project.clone(),
                    title: task.into(),
                    ..Default::default()
                })),
            };
            hub.store()
                .append(RESERVED_HUB_ID, seq, seq, &e.encode_to_vec())
                .unwrap();
        }
        for (project, title) in [(&first, "first one"), (&last, "last one")] {
            hub.store()
                .set_setting(
                    &format!("board.{project}"),
                    board_text(&[("t-1", title, None)]).as_bytes(),
                )
                .unwrap();
        }
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let mut links = Vec::new();
        for n in ["old", "new"] {
            links.push(hub.node_link_opened(n, Vec::new(), 7).unwrap());
            hub.board_join_settled(n, &folded);
        }
        assert_eq!(listed_titles(&hub, &folded), ["first one", "last one"]);
        drop(links);
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0115 board, as an older hub stored it.
    fn board_text(tasks: &[(&str, &str, Option<&str>)]) -> String {
        let tasks: Vec<serde_json::Value> = tasks
            .iter()
            .map(|(id, title, owner)| serde_json::json!({"id": id, "title": title, "detail": "", "depends_on": [], "done": false, "owner": owner, "summary": ""}))
            .collect();
        serde_json::json!({"next": 3, "tasks": tasks, "leases": []}).to_string()
    }

    /// The titles `task_list` gives for `project` on `hub`, sorted.
    fn listed_titles(hub: &Hub, project: &str) -> Vec<String> {
        match hub
            .board_call("new", &board_call_0115(project, "task_list", "{}"), 6)
            .verdict
        {
            crate::board::Verdict::Done { result, .. } => {
                let v: serde_json::Value =
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap_or("null"))
                        .unwrap();
                let mut t: Vec<String> = v
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| t["title"].as_str().unwrap().to_string())
                    .collect();
                t.sort();
                t
            }
            other => panic!("{other:?}"),
        }
    }

    /// The ADR-0115 merge scenario of the tests below: the folded board's `t-1` and `t-2`, and the older spelling's `t-1`, claimed by
    /// `old/a`. The hub is opened again on its file, so the agents are still running and their nodes did not start again since (a
    /// node that did lost its agents, and their claims go back as the board loads); the machines in `linked` connect.
    fn merge_scenario(
        name: &str,
        linked: &[&str],
    ) -> (
        Hub,
        std::path::PathBuf,
        String,
        Vec<crate::router::Registration>,
    ) {
        let (hub, path) = hub_on_file(name);
        let (old, folded) = two_spellings(&hub);
        let put = |spelling: &str, text: String| {
            hub.store()
                .set_setting(&format!("board.{spelling}"), text.as_bytes())
                .unwrap();
        };
        put(
            &folded,
            board_text(&[("t-1", "folded one", None), ("t-2", "folded two", None)]),
        );
        put(&old, board_text(&[("t-1", "cased one", Some("old/a"))]));
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let mut links = Vec::new();
        for n in linked {
            links.push(hub.node_link_opened(n, Vec::new(), 5).unwrap().0);
        }
        for n in ["old", "new"] {
            hub.board_join_settled(n, &folded);
        }
        (hub, path, folded, links)
    }

    /// #1150 (ADR-0115 notes 1 and 2): merging an older hub's boards tells the window of each task given a new id and of the task
    /// that kept the id (it showed both boards' `t-1` as one), and tells the owner of a moved task its new id (`task_moved`, as after
    /// a join), once.
    #[test]
    fn a_board_merge_restates_the_tasks_it_renamed_and_tells_their_owners() {
        let (hub, path, folded, links) = merge_scenario("adr0115-merge-events", &["old", "new"]);
        let first = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        let view = hub.view().0;
        let task = |title: &str| {
            view.tasks
                .iter()
                .find(|(_, t)| t.title == title)
                .map(|(k, t)| (k.clone(), t.owner.clone()))
        };
        assert_eq!(
            task("folded one"),
            Some((format!("{folded}/t-1"), String::new())),
            "{:?}",
            view.tasks
        );
        let (moved_key, owner) = task("cased one").expect("the moved task is shown");
        assert_eq!(owner, "old/a", "its owner keeps it under its new id");
        let moved = moved_key
            .strip_prefix(&format!("{folded}/"))
            .unwrap()
            .to_string();
        assert_ne!(moved, "t-1");
        assert!(
            task("folded two").is_none(),
            "a task whose id no other board had is not restated"
        );
        assert_eq!(
            first.notices,
            [crate::board::Notice {
                to_node: "old".into(),
                to_agent: "a".into(),
                body: serde_json::json!({"board": "task_moved", "from": "t-1", "to": moved})
                    .to_string(),
            }]
        );
        let again = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 7);
        assert!(again.notices.is_empty());
        assert!(hub.take_owed_notices("old").is_empty());
        drop(links);
        drop(hub);
        remove_db(&path);
    }

    /// #1150 (review of #1223, H2): after a hub start, the merge runs at the first board call, often before every machine is back. A
    /// notice for an agent whose machine is not connected is kept and given when it connects, once; nothing is sent to it before.
    #[test]
    fn a_board_merge_notice_for_a_machine_not_connected_waits_for_it() {
        let (hub, path, folded, mut links) = merge_scenario("adr0115-merge-owed", &["new"]);
        let first = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        assert!(first.notices.is_empty(), "{:?}", first.notices);
        links.push(hub.node_link_opened("old", Vec::new(), 7).unwrap().0);
        let owed = hub.take_owed_notices("old");
        assert_eq!(owed.len(), 1, "{owed:?}");
        assert_eq!(
            (owed[0].to_node.as_str(), owed[0].to_agent.as_str()),
            ("old", "a")
        );
        assert!(owed[0].body.contains("task_moved"), "{}", owed[0].body);
        assert!(hub.take_owed_notices("old").is_empty(), "given once");
        drop(links);
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn case_lease_restore_publishes_and_persists_notices_for_the_two_holders() {
        let (hub, path) = hub_on_file("case-lease-restore-notices");
        let (_, folded) = two_spellings(&hub);
        let key = format!("board.{folded}");
        hub.store()
            .set_setting(
                &key,
                serde_json::json!({
                    "next": 1,
                    "tasks": [],
                    "leases": [
                        {"path": "Src/Σ.rs", "holder": "new/a", "expires_at_ms": 1000},
                        {"path": "src/ς.rs", "holder": "old/a", "expires_at_ms": 1100}
                    ]
                })
                .to_string()
                .as_bytes(),
            )
            .unwrap();
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let link = hub.node_link_opened("new", Vec::new(), 5).unwrap().0;
        for node in ["old", "new"] {
            hub.board_join_settled(node, &folded);
        }
        let restored = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        assert!(matches!(
            restored.verdict,
            crate::board::Verdict::Done { .. }
        ));
        assert_eq!(restored.notices.len(), 1);
        assert_eq!(restored.notices[0].to_node, "new");
        let notice: serde_json::Value = serde_json::from_str(&restored.notices[0].body).unwrap();
        assert_eq!(
            notice,
            serde_json::json!({"board": "lease_conflict", "path": "src/ς.rs", "other": "old/a"})
        );
        let stored: serde_json::Value =
            serde_json::from_slice(&hub.store().setting(&key).unwrap().unwrap()).unwrap();
        assert_eq!(stored["leases"].as_array().unwrap().len(), 1);
        assert_eq!(stored["leases"][0]["path"], "Src/Σ.rs");

        drop(link);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let owed = hub.take_owed_notices("old");
        assert_eq!(owed.len(), 1);
        let notice: serde_json::Value = serde_json::from_str(&owed[0].body).unwrap();
        assert_eq!(
            notice,
            serde_json::json!({"board": "lease_refused", "path": "src/ς.rs", "holder": "new/a"})
        );
        assert!(hub.take_owed_notices("old").is_empty());
        drop(hub);
        remove_db(&path);
    }

    /// #1150: a notice owed to a machine that is not connected is stored with the merge that made it (the merge never runs again to
    /// make it twice), so a hub that restarts before the machine is back still gives it, once. Forgetting the machine drops them.
    #[test]
    fn a_board_merge_notice_owed_to_a_machine_outlives_a_hub_restart() {
        let (hub, path, folded, links) = merge_scenario("adr0115-merge-owed-restart", &["new"]);
        let first = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        assert!(first.notices.is_empty(), "{:?}", first.notices);
        drop(links);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let link = hub.node_link_opened("old", Vec::new(), 7).unwrap().0;
        let owed = hub.take_owed_notices("old");
        assert_eq!(owed.len(), 1, "{owed:?}");
        assert_eq!(
            (owed[0].to_node.as_str(), owed[0].to_agent.as_str()),
            ("old", "a")
        );
        assert!(owed[0].body.contains("task_moved"), "{}", owed[0].body);
        assert!(hub.take_owed_notices("old").is_empty(), "given once");
        assert_eq!(
            hub.store().setting("board-notices.old").unwrap(),
            None,
            "given notices leave no row"
        );
        drop(link);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(
            hub.take_owed_notices("old").is_empty(),
            "given once, across restarts too"
        );
        drop(hub);
        remove_db(&path);

        // A machine forgotten before it came back is owed nothing.
        let (hub, path, folded, links) = merge_scenario("adr0115-merge-owed-forget", &["new"]);
        hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        hub.forget_node("old", false, 7).unwrap();
        drop(links);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(hub.take_owed_notices("old").is_empty());
        assert_eq!(hub.store().setting("board-notices.old").unwrap(), None);
        drop(hub);
        remove_db(&path);

        // Review of #1234: a merge after the machine was forgotten owes its agents nothing (they are not counted as running).
        let (hub, path, folded, links) = merge_scenario("adr0115-merge-forgot-first", &["new"]);
        hub.forget_node("old", false, 6).unwrap();
        hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 7);
        assert_eq!(hub.store().setting("board-notices.old").unwrap(), None);
        drop(links);
        drop(hub);
        remove_db(&path);
    }

    /// #1150 (ADR-0115 note 3): the merged board and its `board-merged.<spelling>` markers are stored together. When the store
    /// refuses the markers, the folded board is used alone (nothing of the merge is stored), a change made meanwhile is kept, and the
    /// next start merges once: no task is added twice, none is lost.
    #[test]
    fn a_board_merge_whose_markers_are_refused_never_adds_tasks_twice() {
        let (hub, path) = hub_on_file("adr0115-merge-markers");
        let (old, folded) = two_spellings(&hub);
        for (spelling, title) in [(&folded, "folded one"), (&old, "cased one")] {
            hub.store()
                .set_setting(
                    &format!("board.{spelling}"),
                    board_text(&[("t-1", title, None)]).as_bytes(),
                )
                .unwrap();
        }
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER no_markers BEFORE INSERT ON settings WHEN NEW.key LIKE 'board-merged.%'
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        for n in ["old", "new"] {
            hub.board_join_settled(n, &folded);
        }
        assert_eq!(listed_titles(&hub, &folded), ["folded one"]);
        let made = hub.board_call(
            "new",
            &board_call_0115(&folded, "task_create", r#"{"title": "made meanwhile"}"#),
            7,
        );
        assert!(
            matches!(
                made.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            made.verdict
        );
        other.execute_batch("DROP TRIGGER no_markers;").unwrap();
        drop(other);
        drop(hub);
        for _ in 0..2 {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            for n in ["old", "new"] {
                let _ = hub.node_link_opened(n, Vec::new(), 8).unwrap();
                hub.board_join_settled(n, &folded);
            }
            assert_eq!(
                listed_titles(&hub, &folded),
                ["cased one", "folded one", "made meanwhile"]
            );
        }
        remove_db(&path);
    }

    /// F2420: a board an older hub stored under another spelling, which the restore refuses on its own, is left out of the merge:
    /// the folded board loads and takes changes, the old record stays as stored, it is remembered as skipped (not as merged), and a
    /// restart does not take it in. An unreadable one is left out the same way. Two boards that each load but are refused together
    /// (two live leases under one id) leave the folded board alone, nothing marked, and the merge is tried again later: no task is
    /// lost or added twice.
    #[test]
    fn a_damaged_board_of_another_spelling_is_left_out_and_the_folded_board_works() {
        let board = |title: &str, extra: serde_json::Value, leases: serde_json::Value| {
            let mut t = serde_json::json!({"id": "t-1", "title": title, "detail": "", "depends_on": [],
                "done": false, "summary": ""});
            t.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::json!({"next": 2, "tasks": [t], "leases": leases})
                .to_string()
                .into_bytes()
        };
        let none = serde_json::json!({});
        let with_next = |bytes: Vec<u8>, next: u64| {
            let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            v["next"] = serde_json::json!(next);
            v.to_string().into_bytes()
        };
        let folded_board = board("folded one", none.clone(), serde_json::json!([]));
        let cases: [(&str, Vec<u8>, Vec<u8>, bool); 4] = [
            (
                "f2420-fields",
                folded_board.clone(),
                board(
                    "cased one",
                    serde_json::json!({"fields": [256]}),
                    serde_json::json!([]),
                ),
                true,
            ),
            // An agent id with a `/`, which hubs took and stored before bdbd12928.
            (
                "f2420-owner",
                folded_board.clone(),
                board(
                    "cased one",
                    serde_json::json!({"owner": "old/x/y"}),
                    serde_json::json!([]),
                ),
                true,
            ),
            (
                "f2420-unreadable",
                folded_board.clone(),
                b"not json".to_vec(),
                true,
            ),
            // Each loads alone, but the merged board's counter cannot take both live leases (`next` plus the live leases
            // overflows). Two boards that each hold a live `l-1` no longer collide: the merge gives one of them a new id (t-3451).
            (
                "f2420-together",
                with_next(
                    board(
                        "folded one",
                        none.clone(),
                        serde_json::json!([{"path": "a.rs", "holder": "new/a",
                            "expires_at_ms": 4_000_000_000_000u64, "lease_id": "l-5"}]),
                    ),
                    u64::MAX - 2,
                ),
                board(
                    "cased one",
                    none.clone(),
                    serde_json::json!([
                        {"path": "b.rs", "holder": "old/a", "expires_at_ms": 4_000_000_000_000u64, "lease_id": "l-1"},
                        {"path": "c.rs", "holder": "old/a", "expires_at_ms": 4_000_000_000_000u64, "lease_id": "l-1"}
                    ]),
                ),
                false,
            ),
        ];
        for (name, folded_bytes, legacy, skipped) in cases {
            let (hub, path) = hub_on_file(name);
            let (old, folded) = two_spellings(&hub);
            hub.store()
                .set_setting(&format!("board.{folded}"), &folded_bytes)
                .unwrap();
            hub.store()
                .set_setting(&format!("board.{old}"), &legacy)
                .unwrap();
            drop(hub);
            for round in 0..2 {
                let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
                let links: Vec<_> = ["old", "new"]
                    .iter()
                    .map(|n| hub.node_link_opened(n, Vec::new(), 5).unwrap().0)
                    .collect();
                for n in ["old", "new"] {
                    hub.board_join_settled(n, &folded);
                }
                let setting = |key: String| hub.store().setting(&key).unwrap();
                let titles = listed_titles(&hub, &folded);
                // Once the folded board changed, the lease that kept the two apart may have ended, and the merge may then
                // take the old board in, once.
                let merged_now = setting(format!("board-merged.{old}")).is_some();
                let mut expected = vec!["folded one"];
                if round == 1 {
                    expected.push("made after");
                }
                if merged_now {
                    expected.insert(0, "cased one");
                }
                assert_eq!(titles, expected, "{name} {round}");
                assert!(!merged_now || (!skipped && round == 1), "{name} {round}");
                if round == 0 {
                    let made = hub.board_call(
                        "new",
                        &board_call_0115(&folded, "task_create", r#"{"title": "made after"}"#),
                        7,
                    );
                    assert!(
                        matches!(
                            made.verdict,
                            crate::board::Verdict::Done {
                                is_error: false,
                                ..
                            }
                        ),
                        "{name}: {:?}",
                        made.verdict
                    );
                }
                assert_eq!(
                    setting(format!("board.{old}")),
                    Some(legacy.clone()),
                    "{name}"
                );
                assert_eq!(
                    setting(format!("board-skipped.{old}")),
                    skipped.then(|| folded.as_bytes().to_vec()),
                    "{name}"
                );
                drop(links);
            }
            remove_db(&path);
        }
    }

    /// A hub on a file, another connection to the same file (what another process is: `agora hub login`, the front door, `agora hub
    /// code`), and a cleanup.
    fn hub_on_file(name: &str) -> (Hub, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("agora-hub-{name}-{}.db", std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
        (Hub::open(SqliteStore::open(&path).unwrap()).unwrap(), path)
    }

    fn remove_db(path: &std::path::Path) {
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
    }

    fn shared_plain_project_for_repeat_test(hub: &Hub) {
        let sup = support();
        for node in ["n", "other"] {
            let mut session = open_session(hub, &sup, node);
            hub.ingest(&mut session, &online(node, 1)).unwrap();
            for event in in_project(node, 2, "p") {
                hub.ingest(&mut session, &event).unwrap();
            }
        }
    }

    #[test]
    fn a_join_answer_survives_a_closed_link_and_a_hub_reopen_without_a_second_card() {
        use agora_protocol::v1::{BoardJoinResult, BoardJoinTask};
        let (hub, path) = hub_on_file("ordinary-join-repeat");
        shared_plain_project_for_repeat_test(&hub);
        let work = BoardJoinResult {
            tasks: vec![BoardJoinTask {
                task_id: "t-8".into(),
                title: "kept card".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(hub.board_joined("n", "p", &work, None, 99).is_empty());
        assert!(hub.view().0.tasks.is_empty());
        // The asked connection has already ended. Its offer, captured at ask time,
        // must still govern the answer that was in flight.
        hub.board_joined("n", "p", &work, Some(true), 100);
        assert_eq!(hub.view().0.tasks.len(), 1);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        hub.board_joined("n", "p", &work, Some(true), 101);
        assert_eq!(hub.view().0.tasks.len(), 1);
        assert!(hub
            .store()
            .setting(&super::board_join_repeat::RepeatMap::key("n", "p"))
            .unwrap()
            .is_some());
        remove_db(&path);
    }

    #[test]
    fn a_repeated_join_does_not_restore_a_released_path() {
        use agora_protocol::v1::{BoardJoinLease, BoardJoinResult, BoardJoinTask};
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        shared_plain_project_for_repeat_test(&hub);
        let now = crate::server::now_ms();
        let first = BoardJoinResult {
            tasks: vec![BoardJoinTask {
                task_id: "t-8".into(),
                title: "kept card".into(),
                ..Default::default()
            }],
            leases: vec![BoardJoinLease {
                path: "src/held.rs".into(),
                agent_id: "a".into(),
                expires_at_ms: now + 300_000,
            }],
        };
        hub.board_joined("n", "p", &first, Some(true), now);
        assert_eq!(hub.view().0.leases.len(), 1);
        let lease = lease_try(&hub, "n", "src/held.rs").unwrap();
        board_result(call_task_board(
            &hub,
            "n",
            "lease_release",
            serde_json::json!({"lease_id": lease}),
        ));
        assert!(hub.view().0.leases.is_empty());
        let repeated = BoardJoinResult {
            tasks: first.tasks,
            leases: Vec::new(),
        };
        hub.board_joined("n", "p", &repeated, Some(true), now + 1);
        assert!(hub.view().0.leases.is_empty());
        assert!(lease_try(&hub, "other", "src/held.rs").is_ok());
    }

    #[test]
    fn a_refused_join_map_write_creates_no_card_notice_or_map_line() {
        use agora_protocol::v1::{BoardJoinResult, BoardJoinTask};
        let (hub, path) = hub_on_file("ordinary-join-refused-map");
        shared_plain_project_for_repeat_test(&hub);
        let work = BoardJoinResult {
            tasks: vec![BoardJoinTask {
                task_id: "t-8".into(),
                title: "kept card".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER no_join_map BEFORE INSERT ON settings WHEN NEW.key LIKE 'board_join_repeat.%'
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        assert!(hub
            .board_joined("n", "p", &work, Some(true), 100)
            .is_empty());
        assert!(hub.view().0.tasks.is_empty());
        assert!(hub
            .store()
            .setting(&super::board_join_repeat::RepeatMap::key("n", "p"))
            .unwrap()
            .is_none());
        other.execute_batch("DROP TRIGGER no_join_map;").unwrap();
        hub.board_joined("n", "p", &work, Some(true), 101);
        assert_eq!(hub.view().0.tasks.len(), 1);
        drop(other);
        drop(hub);
        remove_db(&path);
    }

    fn call_task_board(
        hub: &Hub,
        node: &str,
        tool: &str,
        args: serde_json::Value,
    ) -> crate::board::Answer {
        hub.board_call(
            node,
            &agora_protocol::v1::BoardCall {
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: tool.into(),
                arguments_json: args.to_string(),
                ..Default::default()
            },
            crate::server::now_ms(),
        )
    }

    fn board_result(answer: crate::board::Answer) -> serde_json::Value {
        let crate::board::Verdict::Done {
            result,
            is_error: false,
        } = answer.verdict
        else {
            panic!("board refused: {:?}", answer.verdict);
        };
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn stage_handoff(hub: &Hub, caps: Vec<String>) -> (String, Vec<crate::router::Registration>) {
        let support = support();
        let mut links = Vec::new();
        for (index, node) in ["giver", "receiver"].into_iter().enumerate() {
            let (registration, _, _) = hub.node_link_opened(node, caps.clone(), 10).unwrap();
            links.push(registration);
            let mut session = open_session(hub, &support, node);
            let mut started = Event::decode(agent(node, 1, "a").as_slice()).unwrap();
            let Some(Body::AgentStarted(a)) = started.body.as_mut() else {
                panic!("expected an agent start");
            };
            a.run_id = vec![index as u8 + 1; 16];
            a.first_run_id = a.run_id.clone();
            hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
        }
        let task = board_result(call_task_board(
            hub,
            "giver",
            "task_create",
            serde_json::json!({"title": "handoff"}),
        ));
        let id = task["task_id"].as_str().unwrap().to_string();
        board_result(call_task_board(
            hub,
            "giver",
            "task_claim",
            serde_json::json!({"task_id": id}),
        ));
        (id, links)
    }

    fn transfer(hub: &Hub, id: &str) -> crate::board::Answer {
        call_task_board(
            hub,
            "giver",
            "handoff",
            serde_json::json!({
                "to": "receiver/a", "task_id": id, "summary": "context", "refs": ["commit"]
            }),
        )
    }

    fn emit_node_event(hub: &Hub, node: &str, seq: u64, body: Body) {
        let support = support();
        let mut session = open_session(hub, &support, node);
        hub.ingest(
            &mut session,
            &Event {
                producer_id: node.into(),
                seq,
                at_ms: crate::server::now_ms(),
                body: Some(body),
            }
            .encode_to_vec(),
        )
        .unwrap();
    }

    #[test]
    fn an_assignment_anchor_freezes_and_replays_its_verified_context() {
        use agora_protocol::handshake::BOARD_TASK_ANCHORS_V1;
        use agora_protocol::v1::{
            AgentWorkspaceBound, BoardCall, TaskOwnerContext, WorkspaceRegistered,
        };
        use serde_json::json;

        let (hub, path) = hub_on_file("task-anchor");
        let (_other_task, links) = stage_handoff(&hub, vec![BOARD_TASK_ANCHORS_V1.into()]);
        emit_node_event(
            &hub,
            "giver",
            2,
            Body::WorkspaceRegistered(WorkspaceRegistered {
                workspace_id: "directory:/private/task".into(),
                path: "/private/task".into(),
                node_id: "giver".into(),
                project_id: "p".into(),
                ..Default::default()
            }),
        );
        emit_node_event(
            &hub,
            "giver",
            3,
            Body::AgentWorkspaceBound(AgentWorkspaceBound {
                agent_id: "a".into(),
                workspace_id: "directory:/private/task".into(),
            }),
        );
        let make = |title| {
            board_result(call_task_board(
                &hub,
                "giver",
                "task_create",
                json!({ "title": title }),
            ))["task_id"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let claim = |task: &str, run| {
            board_result(hub.board_call(
                "giver",
                &BoardCall {
                    project_id: "p".into(),
                    tool: "task_claim".into(),
                    arguments_json: json!({"task_id": task}).to_string(),
                    from_agent: "a".into(),
                    owner_context: Some(TaskOwnerContext {
                        run_id: vec![run; 16],
                        conversation_id: vec![3; 16],
                        branch: "topic/at-assignment".into(),
                        head: "a".repeat(40),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                100,
            ))
        };
        let task = make("Capture");
        claim(&task, 1);
        let wrong_run = make("Wrong run");
        claim(&wrong_run, 99);
        let key = format!("p/{task}");
        let original = hub.view().0.tasks[&key].anchor.clone().unwrap();
        let context = original.context.as_ref().unwrap();
        assert_eq!(context.workspace_id.len(), 64);
        assert!(!context.workspace_id.contains("/private"));
        assert_eq!(context.branch, "topic/at-assignment");
        assert_eq!(context.conversation_id, vec![3; 16]);
        assert!(hub.view().0.tasks[&format!("p/{wrong_run}")]
            .anchor
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap()
            .conversation_id
            .is_empty());
        board_result(call_task_board(
            &hub,
            "giver",
            "task_complete",
            json!({ "task_id": task, "summary": "done" }),
        ));
        assert_eq!(hub.view().0.tasks[&key].anchor, Some(original.clone()));
        drop(links);
        drop(hub);
        let reopened = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert_eq!(reopened.view().0.tasks[&key].anchor, Some(original));
        drop(reopened);
        // The `-wal`/`-shm` too: removing only the file left them in the temp folder on every run.
        remove_db(&path);
    }

    #[test]
    fn subtasks_obey_board_capability_scope_limits_and_replay() {
        use agora_mesh::mcp::SUBTASK_TOOL;
        use agora_protocol::handshake::BOARD_SUBTASKS_V1;
        use serde_json::json;

        let (hub, path) = hub_on_file("board-subtasks");
        let (root, _links) = stage_handoff(&hub, vec![BOARD_SUBTASKS_V1.into()]);
        let create = |hub: &Hub, node: &str, parent: &str, title: &str| {
            call_task_board(
                hub,
                node,
                SUBTASK_TOOL,
                json!({"parent_task_id": parent, "title": title}),
            )
        };
        let error = |answer: crate::board::Answer| {
            let crate::board::Verdict::Done {
                result,
                is_error: true,
            } = answer.verdict
            else {
                panic!("expected a board refusal: {:?}", answer.verdict);
            };
            agora_mesh::mcp::tool_result_value(&result).unwrap()
        };

        let before = hub.view().1;
        assert_eq!(
            error(create(&hub, "giver", &root, "disabled"))["error"]["code"],
            "board.subtasks_unavailable"
        );
        assert_eq!(hub.view().1, before);
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(15).unwrap();

        let (_old_link, _commands, _) = hub.node_link_opened("receiver", Vec::new(), 16).unwrap();
        let before = hub.view().1;
        assert_eq!(
            error(create(&hub, "receiver", &root, "old node"))["error"]["code"],
            "board.subtasks_unavailable"
        );
        let (_link, _commands, _) = hub
            .node_link_opened("receiver", vec![BOARD_SUBTASKS_V1.into()], 17)
            .unwrap();
        assert!(before < hub.view().1, "the replacement is recorded");
        let before = hub.view().1;
        assert_eq!(
            error(create(&hub, "giver", "t-99999", "absent parent"))["error"]["code"],
            "task.not_found"
        );
        assert_eq!(hub.view().1, before);

        let child = board_result(create(&hub, "receiver", &root, "child"))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let grandchild = board_result(create(&hub, "giver", &child, "grandchild"))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let after_family = hub.view().1;
        let too_deep = error(create(&hub, "giver", &grandchild, "too deep"));
        assert_eq!(too_deep["error"]["code"], "task.subtask_limit");
        assert_eq!(too_deep["error"]["params"]["limit"], 3);
        assert_eq!(hub.view().1, after_family);

        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TRIGGER refuse_child BEFORE INSERT ON settings WHEN NEW.key = 'board.p' BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
        let failed = create(&hub, "giver", &root, "disk refused");
        assert!(
            matches!(failed.verdict, crate::board::Verdict::Invalid(e) if e.code == agora_protocol::ErrorCode::Internal)
        );
        assert_eq!(hub.view().1, after_family);
        connection
            .execute_batch("DROP TRIGGER refuse_child;")
            .unwrap();
        drop(connection);

        // Both agents, so neither passes the 30 creations a minute an agent's own calls may make (t-568).
        for i in 1..49 {
            let by = if i % 2 == 0 { "giver" } else { "receiver" };
            board_result(create(&hub, by, &root, "sibling"));
        }
        let before_finish = hub.view().1;
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| create(&hub, "giver", &root, "last slot one"));
            let b = scope.spawn(|| create(&hub, "receiver", &root, "last slot two"));
            (a.join().unwrap(), b.join().unwrap())
        });
        let refused = match (&a.verdict, &b.verdict) {
            (
                crate::board::Verdict::Done {
                    is_error: false, ..
                },
                _,
            ) => b,
            (
                _,
                crate::board::Verdict::Done {
                    is_error: false, ..
                },
            ) => a,
            _ => panic!("one creation must succeed"),
        };
        let limit = error(refused);
        assert_eq!(limit["error"]["code"], "task.subtask_limit");
        assert_eq!(limit["error"]["params"]["limit"], 50);
        assert_eq!(hub.view().1, before_finish + 3);
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let replay = hub.subscribe(Some(before_finish)).unwrap();
        let missed = replay.backlog.all().unwrap();
        let task_events: Vec<_> = missed
            .iter()
            .filter_map(|d| d.event.body.as_ref())
            .filter(|body| {
                matches!(
                    body,
                    Body::TaskChanged(_) | Body::TaskParentLinked(_) | Body::TaskHistoryRecorded(_)
                )
            })
            .collect();
        assert!(
            matches!(&task_events[..], [Body::TaskChanged(task), Body::TaskParentLinked(link), Body::TaskHistoryRecorded(history)]
            if link.task_id == task.task_id && link.parent_task_id == root && history.task_id == task.task_id
                && history.entry.as_ref().is_some_and(|entry| entry.kind() == v1::TaskHistoryKind::Created))
        );
        let (view, pos) = hub.view();
        assert_eq!(
            view.tasks[&format!("p/{child}")].parent_task_id.as_deref(),
            Some(root.as_str())
        );
        let snapshot = crate::server::snapshot_of(&view, pos);
        assert_eq!(
            snapshot
                .tasks
                .iter()
                .filter(|t| t.parent_task_id.as_deref() == Some(root.as_str()))
                .count(),
            50
        );
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|node| {
                hub.board_join_settled(node, "p");
                hub.node_link_opened(node, vec![BOARD_SUBTASKS_V1.into()], 20)
                    .unwrap()
            })
            .collect();
        let listed = board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            json!({"task_id": grandchild}),
        ));
        assert_eq!(listed[0]["parent_task_id"], child);
        assert!(listed[0]["owner"].is_null());

        let support = support();
        let mut session = open_session(&hub, &support, "giver");
        let forged = Event {
            producer_id: "giver".into(),
            seq: 2,
            at_ms: 25,
            body: Some(Body::TaskParentLinked(
                agora_protocol::v1::TaskParentLinked {
                    project_id: "p".into(),
                    task_id: child.clone(),
                    parent_task_id: grandchild,
                },
            )),
        };
        assert!(hub.ingest(&mut session, &forged.encode_to_vec()).is_err());
        assert_eq!(
            hub.view().0.tasks[&format!("p/{child}")]
                .parent_task_id
                .as_deref(),
            Some(root.as_str())
        );
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0130: an accepted report on a project whose channel notices are on keeps one notice (a retry adds none), records a content-free
    /// hint, and the owner reads it in a page; a returned report keeps none, and the settings say whether notices are written.
    #[test]
    fn a_dispatchers_notice_comes_only_from_a_verified_claim_of_their_own_dispatch() {
        use agora_protocol::handshake::TASK_DISPATCH_REF_V1;
        use serde_json::json;
        use v1::{
            PersonalNoticesPage, ProjectNoticesSettingsSet, TaskReviewDecide, TaskReviewDecision,
        };
        let (hub, path) = hub_on_file("dispatcher-notice");
        let (_task, _links) = stage_handoff(&hub, vec![TASK_DISPATCH_REF_V1.into()]);
        hub.project_notices_set(&ProjectNoticesSettingsSet {
            project_id: "p".into(),
            dispatcher: true,
            channel: String::new(),
        })
        .unwrap();
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        let create = |title: &str| {
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_create",
                json!({ "title": title }),
            ))["task_id"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let dispatch = |task: &str, node: &str| {
            let mut req = v1::CommandRequest {
                target_node: node.into(),
                command: Some(v1::command_request::Command::TaskDispatch(
                    v1::TaskDispatch {
                        leader_transfer: None,
                        flow_give: None,
                        leader_give: None,
                        replace_claim_revision: 0,
                        local_board_node_id: String::new(),
                        project_id: "p".into(),
                        task_id: task.into(),
                        agent_id: "a".into(),
                        by_user: String::new(),
                        dispatch_ref: vec![1, 2, 3],
                    },
                )),
                ..Default::default()
            };
            let r = hub.issue_dispatch_ref("eda", &mut req);
            let Some(v1::command_request::Command::TaskDispatch(d)) = req.command else {
                unreachable!()
            };
            (d.dispatch_ref, r)
        };
        let claim = |task: &str, run: u8, reference: &[u8]| {
            board_result(hub.board_call(
                "receiver",
                &v1::BoardCall {
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: "task_claim".into(),
                    arguments_json: json!({ "task_id": task }).to_string(),
                    from_run_id: vec![run; 16],
                    dispatch_ref: reference.to_vec(),
                    ..Default::default()
                },
                crate::server::now_ms(),
            ));
        };
        let report = |task: &str| {
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_complete",
                json!({"task_id": task, "summary": "done"}),
            ));
        };
        let decide = |task: &str, decision: TaskReviewDecision, at: u64| {
            hub.task_review_decide(
                "owner",
                &TaskReviewDecide {
                    project_id: "p".into(),
                    task_id: task.into(),
                    report_revision: 1,
                    decision: decision as i32,
                    return_note: String::new(),
                },
                at,
            )
            .unwrap();
        };
        let page = |user: &str, grants: Option<&[&str]>| {
            let grants = grants.map(|g| {
                g.iter()
                    .map(|s| s.to_string())
                    .collect::<std::collections::BTreeSet<_>>()
            });
            hub.personal_notices_page(
                user,
                grants.as_ref(),
                &PersonalNoticesPage {
                    limit: 50,
                    ..Default::default()
                },
                40,
            )
            .unwrap()
            .notices
        };
        let provenance = |task: &str| crate::dispatch_ref::get(hub.store(), "p", task).unwrap();

        // The client's own value is replaced; a node that does not carry references gets none.
        let first = create("first");
        let (absent, none) = dispatch(&first, "nobody");
        assert!(absent.is_empty() && none.is_none());
        let (written, reference) = dispatch(&first, "receiver");
        let reference = reference.unwrap();
        assert_eq!(written, reference);
        assert_eq!(reference.len(), crate::dispatch_ref::REF_LEN);
        // The claim records the person, unverified until the node's answer says the dispatch was done.
        claim(&first, 2, &reference);
        let p = provenance(&first).unwrap();
        assert_eq!(
            (p.user.as_str(), p.agent.as_str(), p.run, p.verified),
            ("eda", "receiver/a", [2; 16], false)
        );
        hub.dispatch_answered(&reference, true);
        assert!(provenance(&first).unwrap().verified);
        report(&first);
        assert_eq!(hub.personal_hint("eda"), 0);
        decide(&first, TaskReviewDecision::Accept, 30);
        let mine = page("eda", None);
        assert_eq!(mine.len(), 1);
        assert_eq!(
            (
                mine[0].task_id.as_str(),
                mine[0].report_revision,
                mine[0].accepted_ms
            ),
            (first.as_str(), 1, 30)
        );
        assert_eq!(
            hub.personal_hint("eda"),
            1,
            "the recipient's windows are told"
        );
        assert!(
            page("someone-else", None).is_empty(),
            "only the recipient's own"
        );
        assert_eq!(
            page("eda", Some(&["receiver/p"])).len(),
            1,
            "a member who can read the project"
        );
        assert!(
            page("eda", Some(&["receiver/q"])).is_empty(),
            "access lost: left out"
        );
        assert!(provenance(&first).is_none(), "spent");

        // A forged reference, the wrong run, and a dispatch the node did not carry out record nothing (the claim still stands).
        let forged = create("forged");
        let (_, _) = dispatch(&forged, "receiver");
        claim(&forged, 2, &[7; crate::dispatch_ref::REF_LEN]);
        assert!(provenance(&forged).is_none());
        let wrong_run = create("wrong run");
        let (_, r) = dispatch(&wrong_run, "receiver");
        claim(&wrong_run, 9, &r.unwrap());
        assert!(provenance(&wrong_run).is_none());
        let failed = create("failed");
        let (_, r) = dispatch(&failed, "receiver");
        let r = r.unwrap();
        claim(&failed, 2, &r);
        assert!(provenance(&failed).is_some());
        hub.dispatch_answered(&r, false);
        assert!(provenance(&failed).is_none());
        // A returned report: the claim's provenance goes with it, and an acceptance after a new plain claim tells nobody.
        let returned = create("returned");
        let (_, r) = dispatch(&returned, "receiver");
        let r = r.unwrap();
        claim(&returned, 2, &r);
        hub.dispatch_answered(&r, true);
        report(&returned);
        decide(&returned, TaskReviewDecision::Return, 31);
        assert!(provenance(&returned).is_none());
        assert_eq!(page("eda", None).len(), 1);
        assert_eq!(hub.personal_hint("eda"), 1);
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    /// t-18528: a person's give to `a` of `receiver` on a card of its own, claimed with the hub's reference by run 2, whose answer the
    /// node never got: it answers the dispatch as failed. Returns the hub, its file, the card and the reference.
    #[allow(clippy::type_complexity)] // the stand's parts, each used by the tests
    fn a_give_whose_claim_got_no_answer(
        tag: &str,
    ) -> (
        Hub,
        std::path::PathBuf,
        String,
        Vec<u8>,
        Vec<crate::router::Registration>,
    ) {
        use agora_protocol::handshake::TASK_DISPATCH_REF_V1;
        let (hub, path) = hub_on_file(tag);
        let (_task, links) = stage_handoff(&hub, vec![TASK_DISPATCH_REF_V1.into()]);
        let task = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({ "title": "given" }),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let reference = person_gives(&hub, &task);
        claim_with(&hub, &task, &reference);
        assert_eq!(owner_of(&hub, &task), "receiver/a", "the claim is stored");
        hub.dispatch_answered(&reference, false);
        // The links stay open while the stand is used: a later give gets its reference only while `receiver` is linked.
        (hub, path, task, reference, links)
    }

    /// The person `eda`'s dispatch of `task` to `a` of `receiver`: its reference.
    fn person_gives(hub: &Hub, task: &str) -> Vec<u8> {
        let mut req = v1::CommandRequest {
            target_node: "receiver".into(),
            command: Some(v1::command_request::Command::TaskDispatch(
                v1::TaskDispatch {
                    project_id: "p".into(),
                    task_id: task.into(),
                    agent_id: "a".into(),
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        hub.issue_dispatch_ref("eda", &mut req).unwrap()
    }

    /// The claim of `a` with `reference`: its revision, as the hub answered it.
    fn claim_with(hub: &Hub, task: &str, reference: &[u8]) -> String {
        board_result(hub.board_call(
            "receiver",
            &v1::BoardCall {
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: "task_claim".into(),
                arguments_json: serde_json::json!({ "task_id": task }).to_string(),
                from_run_id: vec![2; 16],
                dispatch_ref: reference.to_vec(),
                ..Default::default()
            },
            crate::server::now_ms(),
        ))["claim_revision"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    fn owner_of(hub: &Hub, task: &str) -> String {
        hub.view().0.tasks[&format!("p/{task}")].owner.clone()
    }

    /// The node gives back the claim it got no answer to, by the digest of the give's reference.
    fn given_back_by_digest(hub: &Hub, task: &str, reference: &[u8]) -> crate::board::Answer {
        let digest = ring::digest::digest(&ring::digest::SHA256, reference);
        let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        hub.board_call(
            "receiver",
            &v1::BoardCall {
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: "task_dispatch_release".into(),
                arguments_json: serde_json::json!({ "task_id": task, "dispatch_digest": hex })
                    .to_string(),
                dispatch_failure_reason: v1::DispatchFailureReason::Refused as i32,
                ..Default::default()
            },
            crate::server::now_ms(),
        )
    }

    /// t-18528: a person's give whose claim the hub stored but whose answer never reached the node, which typed nothing and said the give
    /// failed. The node gives the claim back by the digest of the give's reference, and the card is open again; the record that named it is gone.
    #[test]
    fn a_persons_give_whose_claim_got_no_answer_is_given_back() {
        let (hub, path, task, reference, _links) = a_give_whose_claim_got_no_answer("t18528-back");
        let row = |hub: &Hub| crate::dispatch_ref::claim_agent(hub.store(), "p", &task).unwrap();
        assert!(
            crate::dispatch_ref::get(hub.store(), "p", &task)
                .unwrap()
                .is_none(),
            "no provenance"
        );
        assert_eq!(
            row(&hub).as_deref(),
            Some("receiver/a"),
            "its record names the claim"
        );
        let answer = given_back_by_digest(&hub, &task, &reference);
        assert!(
            matches!(
                answer.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            answer.verdict
        );
        assert_eq!(owner_of(&hub, &task), "", "open again");
        assert_eq!(row(&hub), None, "what named it is gone");
        assert!(crate::dispatch_ref::get(hub.store(), "p", &task)
            .unwrap()
            .is_none());
        drop(hub);
        remove_db(&path);
    }

    /// t-19468: a node that started again can ask before the claim it lost is stored. It hears that there is none, and its next try finds it.
    #[test]
    fn a_give_back_that_comes_before_its_claim_finds_it_at_the_next_try() {
        use agora_protocol::handshake::TASK_DISPATCH_REF_V1;
        let (hub, path) = hub_on_file("t19468-early");
        let (_task, _links) = stage_handoff(&hub, vec![TASK_DISPATCH_REF_V1.into()]);
        let task = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({ "title": "asked early" }),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let reference = person_gives(&hub, &task);
        let early = given_back_by_digest(&hub, &task, &reference).verdict;
        assert!(
            matches!(&early, crate::board::Verdict::Done { is_error: true, .. })
                && format!("{early:?}").contains("task.not_found"),
            "{early:?}"
        );
        claim_with(&hub, &task, &reference);
        assert_eq!(owner_of(&hub, &task), "receiver/a", "the claim came after");
        let next = given_back_by_digest(&hub, &task, &reference).verdict;
        assert!(
            matches!(
                &next,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{next:?}"
        );
        assert_eq!(owner_of(&hub, &task), "", "open again");
        drop(hub);
        remove_db(&path);
    }

    /// t-18528: the same after the hub started again between the failed answer and the give-back: what names the claim is stored.
    #[test]
    fn a_persons_unanswered_claim_is_given_back_after_a_hub_restart() {
        let (hub, path, task, reference, _links) =
            a_give_whose_claim_got_no_answer("t18528-restart");
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let row = |hub: &Hub| crate::dispatch_ref::claim_agent(hub.store(), "p", &task).unwrap();
        assert!(
            crate::dispatch_ref::get(hub.store(), "p", &task)
                .unwrap()
                .is_none(),
            "no provenance"
        );
        assert_eq!(
            row(&hub).as_deref(),
            Some("receiver/a"),
            "its record names the claim"
        );
        let answer = given_back_by_digest(&hub, &task, &reference);
        assert!(
            matches!(
                answer.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            answer.verdict
        );
        assert_eq!(owner_of(&hub, &task), "", "open again");
        assert_eq!(row(&hub), None, "what named it is gone");
        drop(hub);
        remove_db(&path);
    }

    /// t-18528: give A's claim is stored and its answer is late; meanwhile the card is let go and given again by B, whose claim got no
    /// answer. A's late success removes nothing of B's: B's claim is given back by its digest afterwards.
    #[test]
    fn a_late_success_of_an_earlier_give_leaves_the_later_record() {
        use agora_protocol::handshake::TASK_DISPATCH_REF_V1;
        let (hub, path) = hub_on_file("t18528-late");
        let (_task, _links) = stage_handoff(&hub, vec![TASK_DISPATCH_REF_V1.into()]);
        let task = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({ "title": "given twice" }),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let first = person_gives(&hub, &task);
        claim_with(&hub, &task, &first);
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_release",
            serde_json::json!({ "task_id": task, "reason": "let go" }),
        ));
        let second = person_gives(&hub, &task);
        claim_with(&hub, &task, &second);
        hub.dispatch_answered(&second, false);
        hub.dispatch_answered(&first, true);
        let row = || crate::dispatch_ref::claim_agent(hub.store(), "p", &task).unwrap();
        assert_eq!(row().as_deref(), Some("receiver/a"), "B's record stays");
        let answer = given_back_by_digest(&hub, &task, &second);
        assert!(
            matches!(
                answer.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            answer.verdict
        );
        assert_eq!(owner_of(&hub, &task), "", "B's claim is given back");
        assert_eq!(row(), None);
        drop(hub);
        remove_db(&path);
    }

    /// t-18528: the node learnt the claim's revision late and gives it back by that revision: the record that named it goes too.
    #[test]
    fn a_release_by_revision_takes_the_record_too() {
        use agora_protocol::handshake::TASK_DISPATCH_REF_V1;
        let (hub, path) = hub_on_file("t18528-revision");
        let (_task, _links) = stage_handoff(&hub, vec![TASK_DISPATCH_REF_V1.into()]);
        let task = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({ "title": "late answer" }),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let reference = person_gives(&hub, &task);
        let revision = claim_with(&hub, &task, &reference);
        assert!(!revision.is_empty(), "the claim says its revision");
        hub.dispatch_answered(&reference, false);
        let row = || crate::dispatch_ref::claim_agent(hub.store(), "p", &task).unwrap();
        assert_eq!(row().as_deref(), Some("receiver/a"));
        let answer = hub.board_call(
            "receiver",
            &v1::BoardCall {
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: "task_dispatch_release".into(),
                arguments_json: serde_json::json!({ "task_id": task, "claim_revision": revision })
                    .to_string(),
                dispatch_failure_reason: v1::DispatchFailureReason::Refused as i32,
                ..Default::default()
            },
            crate::server::now_ms(),
        );
        assert!(
            matches!(
                answer.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            answer.verdict
        );
        assert_eq!(owner_of(&hub, &task), "");
        assert_eq!(row(), None, "the record goes with the claim");
        drop(hub);
        remove_db(&path);
    }

    /// t-18528: the agent let the card go and claimed it again itself before the give-back came. Its own claim stays.
    #[test]
    fn the_agents_own_later_claim_is_not_given_back() {
        let (hub, path, task, reference, _links) = a_give_whose_claim_got_no_answer("t18528-own");
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_release",
            serde_json::json!({ "task_id": task, "reason": "let go" }),
        ));
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            serde_json::json!({ "task_id": task }),
        ));
        let _ = given_back_by_digest(&hub, &task, &reference);
        assert_eq!(owner_of(&hub, &task), "receiver/a", "its own claim stands");
        drop(hub);
        remove_db(&path);
    }

    /// t-18528: the card was let go and given again, by another dispatch with its own reference, before the give-back of the first came.
    /// The second give's claim stays.
    #[test]
    fn another_gives_later_claim_is_not_given_back() {
        let (hub, path, task, reference, _links) = a_give_whose_claim_got_no_answer("t18528-other");
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_release",
            serde_json::json!({ "task_id": task, "reason": "let go" }),
        ));
        let second = person_gives(&hub, &task);
        claim_with(&hub, &task, &second);
        let _ = given_back_by_digest(&hub, &task, &reference);
        assert_eq!(
            owner_of(&hub, &task),
            "receiver/a",
            "the second give's claim stands"
        );
        assert!(crate::dispatch_ref::get(hub.store(), "p", &task)
            .unwrap()
            .is_some());
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn an_accepted_report_leaves_one_channel_notice_and_a_hint() {
        use serde_json::json;
        use v1::{
            ProjectNoticesPage, ProjectNoticesSettingsSet, TaskReviewDecide, TaskReviewDecision,
        };
        let (hub, path) = hub_on_file("channel-notice");
        let (_task, _links) = stage_handoff(&hub, Vec::new());
        let set = ProjectNoticesSettingsSet {
            project_id: "p".into(),
            dispatcher: false,
            channel: "#dev".into(),
        };
        assert_eq!(
            hub.project_notices_set(&ProjectNoticesSettingsSet {
                channel: "dev".into(),
                ..set.clone()
            })
            .unwrap_err()
            .code,
            agora_protocol::ErrorCode::ProtocolInvalidMessage
        );
        hub.project_notices_set(&set).unwrap();
        let before = hub.project_notices_get("p").unwrap();
        assert_eq!(
            (
                before.channel.as_str(),
                before.active,
                before.inactive_reason.as_str()
            ),
            ("#dev", false, "review_off")
        );
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        assert!(hub.project_notices_get("p").unwrap().active);
        let task = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            json!({"title":"notice me"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let submit = || {
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_claim",
                json!({"task_id": task}),
            ));
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_complete",
                json!({"task_id": task, "summary": "done"}),
            ));
        };
        let decide = |revision, decision: TaskReviewDecision| TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
            decision: decision as i32,
            return_note: String::new(),
        };
        let page = |hub: &Hub| {
            hub.project_notices_page(
                &ProjectNoticesPage {
                    project_id: "p".into(),
                    limit: 50,
                    ..Default::default()
                },
                30,
            )
            .unwrap()
        };
        let hints = |hub: &Hub| {
            hub.store()
                .events_after(0, 100_000)
                .unwrap()
                .into_iter()
                .filter_map(|stored| Event::decode(stored.payload.as_slice()).ok())
                .filter(|e| matches!(&e.body, Some(Body::ProjectNoticesChanged(c)) if c.project_id == "p"))
                .count()
        };
        submit();
        hub.task_review_decide("owner", &decide(1, TaskReviewDecision::Return), 21)
            .unwrap();
        assert!(
            page(&hub).notices.is_empty(),
            "a returned report keeps none"
        );
        submit();
        hub.task_review_decide("owner", &decide(2, TaskReviewDecision::Accept), 22)
            .unwrap();
        hub.task_review_decide("owner", &decide(2, TaskReviewDecision::Accept), 23)
            .unwrap();
        let got = page(&hub);
        assert_eq!(got.notices.len(), 1);
        let n = &got.notices[0];
        assert_eq!(
            (
                n.task_id.as_str(),
                n.report_revision,
                n.accepted_ms,
                n.channel.as_str()
            ),
            (task.as_str(), 2, 22, "#dev")
        );
        assert_eq!(hints(&hub), 1);
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0131 step 1: the owner's pickup settings say why pickups are off, and the owner's mark on an open task is the hub's fact,
    /// kept by the view (also after a restart), carried by the snapshot, recorded once, and refused on a task that is not open.
    #[test]
    fn the_owner_marks_an_open_task_for_pickup_and_the_settings_say_why_it_is_off() {
        use agora_protocol::ErrorCode;
        use serde_json::json;
        use v1::{TaskPickupEligibleSet, TaskPickupSettingsSet};
        let (hub, path) = hub_on_file("task-pickup");
        let (_task, _links) = stage_handoff(&hub, Vec::new());
        let set = TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: true,
            node_ids: vec!["receiver".into()],
            agent_kinds: vec!["fake".into()],
        };
        assert_eq!(
            hub.task_pickup_set(&TaskPickupSettingsSet {
                node_ids: vec!["a/b".into()],
                ..set.clone()
            })
            .unwrap_err()
            .code,
            ErrorCode::ProtocolInvalidMessage
        );
        hub.task_pickup_set(&set).unwrap();
        let off = hub.task_pickup_get("p").unwrap();
        assert_eq!(
            (off.enabled, off.active, off.inactive_reason.as_str()),
            (true, false, "review_off")
        );
        let task = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            json!({"title":"take me"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let mark = |eligible: bool, task: &str| TaskPickupEligibleSet {
            project_id: "p".into(),
            task_id: task.into(),
            eligible,
        };
        assert_eq!(
            hub.task_pickup_eligible_set(&mark(true, &task), 30)
                .unwrap_err()
                .code,
            ErrorCode::TaskNotFound,
            "only on a Review-enabled board"
        );
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(31).unwrap();
        let on = hub.task_pickup_get("p").unwrap();
        assert_eq!((on.active, on.inactive_reason.as_str()), (true, ""));
        assert_eq!(
            hub.task_pickup_eligible_set(&mark(true, "nope"), 32)
                .unwrap_err()
                .code,
            ErrorCode::TaskNotFound
        );
        hub.task_pickup_eligible_set(&mark(true, &task), 33)
            .unwrap();
        hub.task_pickup_eligible_set(&mark(true, &task), 34)
            .unwrap();
        let marks = |hub: &Hub| {
            hub.store()
                .events_after(0, 100_000)
                .unwrap()
                .into_iter()
                .filter_map(|stored| Event::decode(stored.payload.as_slice()).ok())
                .filter(
                    |e| matches!(&e.body, Some(Body::TaskPickupEligible(m)) if m.project_id == "p"),
                )
                .count()
        };
        assert_eq!(
            marks(&hub),
            1,
            "asking for what is already so records nothing"
        );
        let key = format!("p/{task}");
        let (view, pos) = hub.view();
        assert!(view.tasks[&key].pickup_eligible);
        let snap = crate::server::snapshot_of(&view, pos);
        assert!(snap
            .tasks
            .iter()
            .any(|t| t.task_id == task && t.pickup_eligible));
        // A claimed task cannot be marked; the mark already made stays until the owner clears it.
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            json!({"task_id": task}),
        ));
        let other = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            json!({"title":"claimed"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            json!({"task_id": other}),
        ));
        assert_eq!(
            hub.task_pickup_eligible_set(&mark(true, &other), 35)
                .unwrap_err()
                .code,
            ErrorCode::TaskNotOpen
        );
        assert!(
            hub.view().0.tasks[&key].pickup_eligible,
            "a claim keeps the mark"
        );
        hub.task_pickup_eligible_set(&mark(false, &task), 36)
            .unwrap();
        assert!(!hub.view().0.tasks[&key].pickup_eligible);
        hub.task_pickup_eligible_set(&mark(true, &other), 37)
            .unwrap_err();
        drop(hub);
        let reopened = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(
            !reopened.view().0.tasks[&key].pickup_eligible,
            "the view after a restart is the log's"
        );
        assert_eq!(marks(&reopened), 2);
        drop(reopened);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0130 Amendment C (t-6547): an agent's `project_notices` reads its own project's notices of the last 7 days, oldest first in
    /// pages, only for the calling run of a machine that agreed and holds the project; `after` is matched only among the project's own
    /// notices, a faster call than one a second gets the last answer again, and the reasons say why the project writes none now.
    #[test]
    fn an_agent_reads_its_own_projects_notices_paged_bounded_and_only_for_its_run() {
        use agora_protocol::handshake::BOARD_PROJECT_NOTICES_V1;
        use serde_json::json;
        let (hub, path) = hub_on_file("agent-notices");
        let (_task, links) = stage_handoff(&hub, vec![BOARD_PROJECT_NOTICES_V1.into()]);
        let now = crate::server::now_ms();
        let mut at = now + 10_000;
        let mut call = |node: &str, run: u8, project: &str, args: serde_json::Value| {
            at += 1000;
            hub.board_call(
                node,
                &v1::BoardCall {
                    from_agent: "a".into(),
                    project_id: project.into(),
                    tool: "project_notices".into(),
                    arguments_json: args.to_string(),
                    from_run_id: vec![run; 16],
                    ..Default::default()
                },
                at,
            )
        };
        let error = |a: crate::board::Answer| -> (String, serde_json::Value) {
            let crate::board::Verdict::Done {
                result,
                is_error: true,
            } = a.verdict
            else {
                panic!("expected a refusal: {:?}", a.verdict);
            };
            let v: serde_json::Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            (
                v["error"]["code"].as_str().unwrap().to_string(),
                v["error"]["params"].clone(),
            )
        };
        let page = board_result;
        let ids = |p: &serde_json::Value| -> Vec<String> {
            p["notices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n["task_id"].as_str().unwrap().to_string())
                .collect()
        };

        // Who may read: the machine must have agreed, the run must be the caller's, the project its own.
        assert_eq!(
            error(call("nobody", 1, "p", json!({}))),
            (
                "protocol.capability_missing".into(),
                json!({"capability": BOARD_PROJECT_NOTICES_V1})
            )
        );
        for (node, run, project) in [("giver", 2, "p"), ("receiver", 1, "p"), ("giver", 1, "q")] {
            assert_eq!(
                error(call(node, run, project, json!({}))).0,
                "auth.forbidden",
                "{node} {run} {project}"
            );
        }
        for bad in [
            json!({"limit": 21}),
            json!({"limit": 0}),
            json!({"project_id": "q"}),
        ] {
            assert_eq!(
                error(call("giver", 1, "p", bad.clone())),
                (
                    "protocol.invalid_message".into(),
                    json!({"field": "arguments_json"})
                ),
                "{bad}"
            );
        }

        // Why none are written: Review first, then a channel.
        let first = page(call("giver", 1, "p", json!({})));
        assert_eq!(
            first,
            json!({"notices": [], "more": false, "inactive_reason": "review_off"})
        );
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        assert_eq!(
            page(call("giver", 1, "p", json!({})))["inactive_reason"],
            "no_channel"
        );
        for project in ["p", "q"] {
            crate::project_notice::set_settings(
                hub.store(),
                &v1::ProjectNoticesSettingsSet {
                    project_id: project.into(),
                    channel: "#dev".into(),
                    ..Default::default()
                },
                project,
            )
            .unwrap()
            .unwrap();
        }
        let notice = |project: &str, task: &str, made: u64| {
            let (key, value) = crate::project_notice::pending(hub.store(), project, task, 1, made)
                .unwrap()
                .unwrap();
            hub.store().set_setting(&key, &value).unwrap();
        };
        notice("p", "t-old", now - 8 * 24 * 3_600_000);
        notice("p", "t-1", now - 3000);
        notice("p", "t-2", now - 2000);
        notice("p", "t-3", now - 1000);
        notice("q", "t-q", now - 2500);

        // The page: the last 7 days only, oldest first, no free text.
        let all = page(call("receiver", 2, "p", json!({})));
        assert_eq!(ids(&all), ["t-1", "t-2", "t-3"]);
        assert_eq!(all["more"], false);
        assert!(all.get("inactive_reason").is_none(), "{all}");
        let row = all["notices"][0].as_object().unwrap();
        let mut keys: Vec<&str> = row.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["accepted_ms", "channel", "notice_id", "task_id"]);
        assert_eq!(row["channel"], "#dev");
        assert_eq!(row["accepted_ms"], now - 3000);

        // Paging by `after`, and an `after` that is not one of the project's own starts from the oldest kept.
        let two = page(call("giver", 1, "p", json!({"limit": 2})));
        assert_eq!(
            (ids(&two), two["more"].clone()),
            (vec!["t-1".to_string(), "t-2".into()], json!(true))
        );
        let after = two["notices"][1]["notice_id"].as_str().unwrap().to_string();
        let rest = page(call("giver", 1, "p", json!({"after": after, "limit": 2})));
        assert_eq!(
            (ids(&rest), rest["more"].clone()),
            (vec!["t-3".to_string()], json!(false))
        );
        let q = crate::project_notice::notice_id("q", "t-q", 1, "#dev");
        let old = crate::project_notice::notice_id("p", "t-old", 1, "#dev");
        for foreign in [q, old, "unknown".to_string()] {
            assert_eq!(
                ids(&page(call(
                    "giver",
                    1,
                    "p",
                    json!({"after": foreign, "limit": 1})
                ))),
                ["t-1"],
                "{foreign}"
            );
        }

        // One read a second per run: a faster call that asks the same gets the last answer, one that asks for another page is refused with
        // when to retry (never the first page again as if it were the next); another run is not held back.
        let at_once = |run: u8, node: &str, args: serde_json::Value, at: u64| {
            page(hub.board_call(
                node,
                &v1::BoardCall {
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: "project_notices".into(),
                    arguments_json: args.to_string(),
                    from_run_id: vec![run; 16],
                    ..Default::default()
                },
                at,
            ))
        };
        let t = at + 5000;
        let first = at_once(1, "giver", json!({"limit": 1}), t);
        assert_eq!(ids(&first), ["t-1"]);
        assert_eq!(at_once(1, "giver", json!({"limit": 1}), t + 400), first);
        let next = json!({"after": first["notices"][0]["notice_id"], "limit": 1});
        let quick = |args: serde_json::Value, at: u64| {
            error(hub.board_call(
                "giver",
                &v1::BoardCall {
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: "project_notices".into(),
                    arguments_json: args.to_string(),
                    from_run_id: vec![1; 16],
                    ..Default::default()
                },
                at,
            ))
        };
        assert_eq!(
            quick(next.clone(), t + 600),
            ("mesh.rate_limited".into(), json!({}))
        );
        assert_eq!(quick(json!({}), t + 999).0, "mesh.rate_limited");
        assert_eq!(
            ids(&at_once(2, "receiver", json!({}), t + 999)),
            ["t-1", "t-2", "t-3"]
        );
        assert_eq!(ids(&at_once(1, "giver", next, t + 1000)), ["t-2"]);

        // A project held by one machine alone writes none.
        let mut links = links;
        hub.node_link_closed(links.remove(1), 1, false, t, t + 2000);
        assert_eq!(
            at_once(1, "giver", json!({}), t + 3000)["inactive_reason"],
            "not_shared"
        );
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0131 step 2: `task_take_next` at the hub. The run is the calling node's own (another node naming it is `unknown_run`), the
    /// owner's settings decide, the first marked open task in creation order is claimed with a `TaskPickedUp` and an outcome row in one
    /// transaction, a retry of the same sequence gets the same answer, an older one is stale, 0 recovers, a run that holds a claim gets
    /// it back, and the limits and the capability are kept.
    #[test]
    fn an_idle_run_takes_the_next_marked_task_once_and_only_for_itself() {
        use agora_protocol::handshake::BOARD_TAKE_NEXT_V1;
        use serde_json::json;
        use v1::{TaskPickupEligibleSet, TaskPickupSettingsSet};
        let (hub, path) = hub_on_file("take-next");
        let (_held, _links) = stage_handoff(&hub, vec![BOARD_TAKE_NEXT_V1.into()]);
        let mut at = crate::server::now_ms() / 1000 * 1000 + 10_000;
        let mut take = |node: &str, run: u8, seq: u64| {
            // A new second each time, so only the limits test meets the limits.
            at += 1000;
            hub.board_call(
                node,
                &v1::BoardCall {
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: "task_take_next".into(),
                    arguments_json: "{}".into(),
                    from_run_id: vec![run; 16],
                    request_seq: seq,
                    ..Default::default()
                },
                at,
            )
        };
        let error = |a: crate::board::Answer| -> (String, serde_json::Value) {
            let crate::board::Verdict::Done {
                result,
                is_error: true,
            } = a.verdict
            else {
                panic!("expected a refusal: {:?}", a.verdict);
            };
            let v: serde_json::Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            (
                v["error"]["code"].as_str().unwrap().to_string(),
                v["error"]["params"].clone(),
            )
        };
        // receiver/a runs as [2; 16]; giver/a as [1; 16] and holds the staged task.
        assert_eq!(
            error(take("receiver", 2, 1)),
            ("task.pickup_off".into(), json!({"reason": "owner_off"}))
        );
        hub.task_pickup_set(&TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: true,
            node_ids: vec!["receiver".into()],
            agent_kinds: vec!["shell".into()],
        })
        .unwrap();
        assert_eq!(
            error(take("receiver", 2, 1)).1,
            json!({"reason": "review_off"})
        );
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        let create = |title: &str, priority: &str| {
            board_result(call_task_board(
                &hub,
                "giver",
                "task_create",
                json!({"title": title, "priority": priority}),
            ))["task_id"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let second = create("second", "low");
        let unmarked = create("unmarked", "urgent");
        let first = create("first", "high");
        for t in [&second, &first] {
            hub.task_pickup_eligible_set(
                &TaskPickupEligibleSet {
                    project_id: "p".into(),
                    task_id: t.clone(),
                    eligible: true,
                },
                21,
            )
            .unwrap();
        }
        // Another node cannot speak for this run, nor a run that is not the agent's current one, nor a run of no agent.
        assert_eq!(
            error(take("giver", 2, 1)).1,
            json!({"reason": "unknown_run"})
        );
        assert_eq!(
            error(take("receiver", 9, 1)).1,
            json!({"reason": "unknown_run"})
        );
        // The giver's run is real but its node is not on the allow-list.
        assert_eq!(error(take("giver", 1, 1)).1, json!({"reason": "node"}));
        assert_eq!(
            board_result(take("receiver", 2, 0)),
            json!({"outcome": "empty", "request_seq": 0}),
            "nothing committed yet"
        );

        let got = board_result(take("receiver", 2, 1));
        assert_eq!(
            (got["outcome"].as_str(), got["request_seq"].as_u64()),
            (Some("claimed"), Some(1))
        );
        assert_eq!(
            got["task"]["task_id"].as_str(),
            Some(first.as_str()),
            "the highest-priority marked task"
        );
        assert_eq!(got["task"]["owner"].as_str(), Some("receiver/a"));
        let picked = hub.view().0.tasks[&format!("p/{first}")]
            .picked_up
            .clone()
            .unwrap();
        assert_eq!(
            (
                picked.node_id.as_str(),
                picked.agent_id.as_str(),
                picked.run_id.as_slice(),
                picked.rule.as_str()
            ),
            ("receiver", "receiver/a", &[2u8; 16][..], "take_next")
        );
        assert!(hub.view().0.tasks[&format!("p/{unmarked}")]
            .owner
            .is_empty());
        // The same sequence again is the same answer; an older one is stale; 0 recovers it.
        assert_eq!(board_result(take("receiver", 2, 1)), got);
        assert_eq!(board_result(take("receiver", 2, 0)), got);
        // A newer request while the run holds the claim gets the claim back, and nothing new is claimed.
        let again = board_result(take("receiver", 2, 2));
        assert_eq!(
            (again["outcome"].as_str(), again["task"]["task_id"].as_str()),
            (Some("existing"), Some(first.as_str()))
        );
        assert_eq!(
            error(take("receiver", 2, 1)),
            ("task.pickup_stale".into(), json!({"committed_seq": "2"}))
        );
        assert!(hub.view().0.tasks[&format!("p/{second}")].owner.is_empty());
        let pickups = |hub: &Hub| {
            hub.store()
                .events_after(0, 100_000)
                .unwrap()
                .into_iter()
                .filter_map(|stored| Event::decode(stored.payload.as_slice()).ok())
                .filter(|e| matches!(&e.body, Some(Body::TaskPickedUp(_))))
                .count()
        };
        assert_eq!(pickups(&hub), 1);
        // The limits: a second request of the run in the same second is refused, and does not count.
        let same = at + 1000;
        let call = |seq: u64| v1::BoardCall {
            from_agent: "a".into(),
            project_id: "p".into(),
            tool: "task_take_next".into(),
            arguments_json: "{}".into(),
            from_run_id: vec![2; 16],
            request_seq: seq,
            ..Default::default()
        };
        board_result(hub.board_call("receiver", &call(3), same));
        assert_eq!(
            error(hub.board_call("receiver", &call(4), same + 10)),
            ("rate.limited".into(), json!({"limit": "1"}))
        );
        // The settings decide at each take: the owner turns it off.
        hub.task_pickup_set(&TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: false,
            node_ids: vec![],
            agent_kinds: vec![],
        })
        .unwrap();
        assert_eq!(
            error(hub.board_call("receiver", &call(4), same + 2000)).1,
            json!({"reason": "owner_off"})
        );
        // A link without the capability is told so.
        drop(_links);
        let (_r, _, _) = hub.node_link_opened("receiver", Vec::new(), 30).unwrap();
        assert_eq!(
            error(hub.board_call("receiver", &call(5), same + 4000)).0,
            "protocol.capability_missing"
        );
        // The outcome row survives a restart.
        drop(_r);
        drop(hub);
        let reopened = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let row = crate::task_pickup::outcome(
            reopened.store(),
            &crate::task_pickup::outcome_key("p", "receiver", &[2; 16]),
        )
        .unwrap()
        .unwrap();
        assert_eq!(row.seq, 3);
        assert_eq!(pickups(&reopened), 1);
        drop(reopened);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn accepted_report_notices_commit_once_and_survive_a_hub_restart() {
        use agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1;
        use serde_json::json;
        use v1::{TaskReviewDecide, TaskReviewDecision};
        let (hub, path) = hub_on_file("parent-review-notice");
        let caps = vec![TASK_ACCEPTANCE_NOTICE_V1.into()];
        let (_task, _links) = stage_handoff(&hub, caps.clone());
        hub.store().enable_task_review("p").unwrap();
        hub.store().enable_task_parent_notices("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        let helper = "receiver";
        let task = board_result(call_task_board(
            &hub,
            helper,
            "task_create",
            json!({"title":"test notice"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let parent = hub.helper_notice_parent("giver", "a", &[1; 16]).unwrap();
        hub.remember_task_notice_parent(Some(crate::helpers::VerifiedParent {
            helper_node: helper.into(),
            helper_agent: "a".into(),
            helper_run: [2; 16],
            parent: parent.clone(),
        }));
        let submit = |hub: &Hub| {
            board_result(call_task_board(
                hub,
                helper,
                "task_claim",
                json!({"task_id": task}),
            ));
            board_result(call_task_board(
                hub,
                helper,
                "task_complete",
                json!({"task_id": task, "summary": "fixture"}),
            ));
        };
        let decide = |revision, decision: TaskReviewDecision| TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
            decision: decision as i32,
            return_note: String::new(),
        };
        submit(&hub);
        hub.task_review_decide("owner", &decide(1, TaskReviewDecision::Return), 21)
            .unwrap();
        assert!(hub.lock().task_notices.is_empty());
        submit(&hub);
        assert_eq!(
            hub.boards.review_parent("p", &task, 2),
            Some(parent.clone())
        );

        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("CREATE TRIGGER refuse_notice BEFORE INSERT ON settings WHEN NEW.key GLOB 'task-acceptance-notice.*' BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
        let accept = decide(2, TaskReviewDecision::Accept);
        assert_eq!(
            hub.task_review_decide("owner", &accept, 22)
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::Internal
        );
        assert!(!hub.view().0.tasks[&format!("p/{task}")].done);
        assert!(hub.lock().task_notices.is_empty());
        db.execute_batch("DROP TRIGGER refuse_notice").unwrap();
        drop(db);

        hub.task_review_decide("owner", &accept, 23).unwrap();
        hub.task_review_decide("owner", &accept, 24).unwrap();
        let pending = hub.lock().task_notices.values().next().unwrap().clone();
        assert_eq!(pending.notice.report_revision, 2);
        assert_eq!(pending.notice.accepted_at_ms, 23);
        assert_eq!(pending.notice.receiver_run_id, parent.run_id);
        assert_eq!(hub.lock().task_notices.len(), 1);
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(hub.view().0.tasks[&format!("p/{task}")].done);
        assert!(hub
            .task_notice_batch(25, &Default::default(), &Default::default())
            .unwrap()
            .is_empty());
        assert!(hub.task_notice_pending(&pending.notice.delivery_id));
        let _old_link = hub.node_link_opened("giver", Vec::new(), 26).unwrap();
        assert!(hub
            .task_notice_batch(27, &Default::default(), &Default::default())
            .unwrap()
            .is_empty());
        let _link = hub.node_link_opened("giver", caps, 28).unwrap();
        let retry = hub
            .task_notice_batch(29, &Default::default(), &Default::default())
            .unwrap();
        assert_eq!(retry.as_slice(), std::slice::from_ref(&pending));
        let receipts = std::collections::BTreeSet::from([pending.notice.delivery_id.clone()]);
        assert!(hub
            .task_notice_batch(30, &receipts, &Default::default())
            .unwrap()
            .is_empty());
        assert!(!hub.task_notice_pending(&pending.notice.delivery_id));
        assert!(hub
            .store()
            .settings_with_prefix(crate::task_notice::QUEUE_PREFIX)
            .unwrap()
            .is_empty());
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0125 Amendment C (t-6479): the owner's switch of a shared board's Review. On records `TaskReviewEnabled` at once for a
    /// shared project; off records `TaskReviewDisabled` and drops the request, so the hub's look never turns it on again; off is
    /// refused while a report waits, naming its task; a switch to the state the board has records nothing; a folder's board is refused.
    #[test]
    fn the_owner_turns_a_shared_boards_review_on_and_off_and_off_waits_for_reports() {
        use agora_protocol::v1::{
            TaskReviewDecide, TaskReviewDecision, TaskReviewSet, TaskReviewState,
        };
        use agora_protocol::ErrorCode;
        use serde_json::json;
        let (hub, path) = hub_on_file("review-switch");
        let (task, _links) = stage_handoff(&hub, Vec::new());
        let set = |enabled| TaskReviewSet {
            project_id: "p".into(),
            enabled,
        };
        let pos = |hub: &Hub| hub.view().1;
        let on = |hub: &Hub| hub.view().0.review_projects.contains("p");
        let requested = |hub: &Hub| hub.store().requested_review_projects().unwrap();
        // A folder's board is one machine's: refused.
        let folder = TaskReviewSet {
            project_id: "folder:abc".into(),
            enabled: true,
        };
        assert_eq!(
            hub.task_review_set(&folder, 10).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        // Off on a board without Review: nothing recorded.
        let before = pos(&hub);
        hub.task_review_set(&set(false), 11).unwrap();
        assert_eq!(pos(&hub), before);
        // On: recorded at once (the project is shared), and kept as the CLI keeps it.
        hub.task_review_set(&set(true), 12).unwrap();
        assert!(on(&hub));
        assert_eq!(pos(&hub), before + 1);
        assert_eq!(requested(&hub), ["p"]);
        hub.task_review_set(&set(true), 13).unwrap();
        assert_eq!(pos(&hub), before + 1, "on again records nothing");
        // A report waits: off is refused, naming its task, and the board keeps Review.
        board_result(call_task_board(
            &hub,
            "giver",
            "task_complete",
            json!({"task_id": task, "summary": "done", "refs": ["test:result"]}),
        ));
        let key = format!("p/{task}");
        let review = hub.view().0.task_reviews[&key].clone();
        assert_eq!(review.state(), TaskReviewState::Pending);
        let refused = hub.task_review_set(&set(false), 14).unwrap_err();
        assert_eq!(refused.code, ErrorCode::TaskReviewPending);
        assert_eq!(
            refused.params.get("task_id"),
            Some(&agora_protocol::ParamValue::Str(task.clone()))
        );
        assert!(on(&hub));
        // Decided: off goes through, and the hub's look does not turn it on again.
        hub.task_review_decide(
            "owner",
            &TaskReviewDecide {
                project_id: "p".into(),
                task_id: task.clone(),
                report_revision: review.report_revision,
                decision: TaskReviewDecision::Accept as i32,
                return_note: String::new(),
            },
            15,
        )
        .unwrap();
        hub.task_review_set(&set(false), 16).unwrap();
        assert!(!on(&hub));
        assert!(requested(&hub).is_empty());
        hub.refresh_task_review_projects(17).unwrap();
        assert!(!on(&hub));
        let (view, at) = hub.view();
        assert!(crate::server::snapshot_of(&view, at)
            .review_enabled_project_ids
            .is_empty());
        let after = pos(&hub);
        hub.task_review_set(&set(false), 18).unwrap();
        assert_eq!(pos(&hub), after, "off again records nothing");
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0189: a Review request stored under a moved repository's old id is the project's under its new id: once two machines share
    /// the project (reporting the new id), the request is published for it.
    #[test]
    fn a_review_opt_in_stored_under_a_moved_projects_old_id_turns_on_under_its_new_one() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let support = support();
        let mut links = Vec::new();
        for (index, node) in ["giver", "receiver"].into_iter().enumerate() {
            let (registration, _, _) = hub.node_link_opened(node, Vec::new(), 10).unwrap();
            links.push(registration);
            let mut session = open_session(&hub, &support, node);
            let mut started = Event::decode(agent(node, 1, "a").as_slice()).unwrap();
            let Some(Body::AgentStarted(a)) = started.body.as_mut() else {
                panic!("expected an agent start");
            };
            a.run_id = vec![index as u8 + 1; 16];
            a.project_id = new.clone();
            hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
        }
        hub.store().enable_task_review(&old).unwrap();
        hub.refresh_task_review_projects(12).unwrap();
        assert!(
            hub.view().0.review_projects.contains(&new),
            "{:?}",
            hub.view().0.review_projects
        );
        assert!(!hub.view().0.review_projects.contains(&old));
        // A2: turning Review off under the new id drops the old id's request too, so the hub's look never turns it on again.
        hub.task_review_set(
            &agora_protocol::v1::TaskReviewSet {
                project_id: new.clone(),
                enabled: false,
            },
            13,
        )
        .unwrap();
        assert!(!hub.view().0.review_projects.contains(&new));
        assert!(hub.store().requested_review_projects().unwrap().is_empty());
        hub.refresh_task_review_projects(14).unwrap();
        assert!(!hub.view().0.review_projects.contains(&new));
    }

    /// ADR-0189: a project's GitHub draft queue kept under its id before the repository moved is the queue of the new id: it is read
    /// there, and the next change writes it under the new id.
    #[test]
    fn a_github_draft_queue_kept_under_a_moved_projects_old_id_is_read_under_its_new_one() {
        use agora_protocol::v1 as v;
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let (hub, support) = (hub(), support());
        let payload = |seq, body| {
            Event {
                producer_id: "n1".into(),
                seq,
                at_ms: 0,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let mut bound = open_session(&hub, &support, "n1");
        hub.ingest(&mut bound, &online("n1", 1)).unwrap();
        hub.ingest(
            &mut bound,
            &payload(
                2,
                Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: "n1".into(),
                    project_id: new.clone(),
                    path: "/project".into(),
                }),
            ),
        )
        .unwrap();
        hub.ingest(
            &mut bound,
            &payload(
                3,
                Body::GithubStateReported(v::GitHubStateReported {
                    project_id: new.clone(),
                    repository_id: 33,
                    repository: "agorawing/agora".into(),
                    checked_at_ms: 10,
                    state: v::GitHubPollState::Current.into(),
                    issues: vec![v::GitHubItem {
                        number: 7,
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            ),
        )
        .unwrap();
        let kept = v::ProjectGitHubDraftQueue {
            repository_id: 33,
            binding_node_id: "n1".into(),
            drafts: vec![v::GitHubActionDraft {
                draft_id: "kept".into(),
                input: Some(v::GitHubActionDraftInput {
                    kind: v::GitHubItemKind::Issue.into(),
                    number: 7,
                    operation: v::GitHubActionOperation::IssueComment.into(),
                    text: "Kept before the move.".into(),
                }),
                investigation_task_id: String::new(),
            }],
        };
        hub.store()
            .set_setting(&format!("github.drafts.{old}"), &kept.encode_to_vec())
            .unwrap();
        let read = v::ProjectGitHubDrafts {
            project_id: new.clone(),
            repository_id: 33,
            binding_node_id: "n1".into(),
            ..Default::default()
        };
        assert_eq!(hub.github_drafts(&read).unwrap(), kept);
        // The old spelling of the id names the same project.
        let by_old = v::ProjectGitHubDrafts {
            project_id: old.clone(),
            ..read.clone()
        };
        assert_eq!(hub.github_drafts(&by_old).unwrap(), kept);

        let dismiss = v::ProjectGitHubDrafts {
            change: Some(v::project_git_hub_drafts::Change::Dismiss("kept".into())),
            ..read.clone()
        };
        // A2: from here the new id's queue is the one in force; the old record, which still holds the draft, is never merged in.
        assert!(hub.github_drafts(&dismiss).unwrap().drafts.is_empty());
        let written = hub
            .store()
            .setting(&format!("github.drafts.{new}"))
            .unwrap()
            .unwrap();
        assert!(v::ProjectGitHubDraftQueue::decode(&*written)
            .unwrap()
            .drafts
            .is_empty());
        assert!(hub.github_drafts(&read).unwrap().drafts.is_empty());
    }

    /// ADR-0189: a GitHub item's investigation task opened before the project's repository moved stays the item's one task under the
    /// new id: asking again gives it, not a second one, and its kept source is the project's.
    #[test]
    fn an_investigation_opened_under_a_moved_projects_old_id_is_still_the_items_one_task() {
        use agora_protocol::v1 as v;
        use sha2::{Digest, Sha256};
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let (hub, support) = (hub(), support());
        let now = crate::server::now_ms() + crate::board::JOIN_WAIT_MS + 100;
        let payload = |node: &str, seq, body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: 0,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let checkout = |node: &str| {
            payload(
                node,
                2,
                Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    project_id: new.clone(),
                    path: "/project".into(),
                }),
            )
        };
        let mut bound = open_session(&hub, &support, "n1");
        hub.ingest(&mut bound, &online("n1", 1)).unwrap();
        hub.ingest(&mut bound, &checkout("n1")).unwrap();
        hub.ingest(
            &mut bound,
            &payload(
                "n1",
                3,
                Body::GithubStateReported(v::GitHubStateReported {
                    project_id: new.clone(),
                    repository_id: 33,
                    repository: "agorawing/agora".into(),
                    checked_at_ms: 10,
                    state: v::GitHubPollState::Current.into(),
                    issues: vec![v::GitHubItem {
                        number: 7,
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            ),
        )
        .unwrap();
        let mut other = open_session(&hub, &support, "n2");
        hub.ingest(&mut other, &online("n2", 1)).unwrap();
        hub.ingest(&mut other, &checkout("n2")).unwrap();
        let request = v::ProjectGitHubInvestigate {
            project_id: new.clone(),
            repository_id: 33,
            number: 7,
            kind: v::GitHubItemKind::Issue.into(),
        };
        let id = hub.github_investigate(&request, now).unwrap();
        // As a hub before the move kept them: the association and the source under the old id.
        let association = |project: &str| {
            let digest = Sha256::digest(format!("{project}\0{}\0issues\0{}", 33, 7));
            format!(
                "github.investigation.{}",
                crate::sshsig::base64_encode(&digest)
            )
        };
        let store = hub.store();
        assert_eq!(
            store.setting(&association(&new)).unwrap().unwrap(),
            id.as_bytes()
        );
        store.remove_setting(&association(&new)).unwrap();
        store
            .set_setting(&association(&old), id.as_bytes())
            .unwrap();
        let source_key = |project: &str| format!("github.investigation.source.{project}/{id}");
        store.remove_setting(&source_key(&new)).unwrap();
        let kept = v::ProjectGitHubInvestigate {
            project_id: old.clone(),
            ..request.clone()
        };
        store
            .set_setting(&source_key(&old), &kept.encode_to_vec())
            .unwrap();

        assert_eq!(hub.github_investigate(&request, now).unwrap(), id);
        assert_eq!(hub.view().0.tasks.len(), 1, "no second task");
        assert_eq!(
            hub.github_investigation_source(&new, &id).unwrap(),
            Some(request.clone())
        );
        // A task that a former association names, but whose kept source is another item (a merged board numbered it anew), is not
        // this item's: a new task is opened.
        store.remove_setting(&source_key(&new)).unwrap();
        store
            .set_setting(
                &source_key(&old),
                &v::ProjectGitHubInvestigate {
                    number: 9,
                    ..kept.clone()
                }
                .encode_to_vec(),
            )
            .unwrap();
        assert_ne!(hub.github_investigate(&request, now).unwrap(), id);
        assert_eq!(hub.view().0.tasks.len(), 2);
    }

    #[test]
    fn a_review_opt_in_waits_for_online_sharing() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_id, mut links) = stage_handoff(&hub, Vec::new());
        let generation = hub.view().0.nodes["receiver"].link_generation;
        assert!(hub.node_link_closed(links.pop().unwrap(), generation, false, 10, 11));
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(12).unwrap();
        assert!(!hub.view().0.review_projects.contains("p"));
        let _receiver = hub.node_link_opened("receiver", Vec::new(), 13).unwrap();
        hub.refresh_task_review_projects(14).unwrap();
        assert!(hub.view().0.review_projects.contains("p"));
    }

    #[test]
    fn review_persists_reports_lets_dependents_start_and_refuses_a_stale_decision() {
        use agora_protocol::v1::{
            TaskReviewDecide, TaskReviewDecision, TaskReviewRead, TaskReviewState,
        };
        use serde_json::json;
        let (hub, path) = hub_on_file("board-review");
        let (task, _links) = stage_handoff(&hub, Vec::new());
        let dependent = board_result(call_task_board(
            &hub,
            "giver",
            "task_create",
            json!({"title": "dependent", "depends_on": [task]}),
        ));
        let dependent = dependent["task_id"].as_str().unwrap();
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(15).unwrap();
        let submit = |hub: &Hub, reporter, summary| {
            board_result(call_task_board(
                hub,
                reporter,
                "task_complete",
                json!({"task_id": task, "summary": summary, "refs": ["test:result"]}),
            ));
        };
        let decide = |revision, decision: TaskReviewDecision| TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
            decision: decision as i32,
            return_note: String::new(),
        };
        let read = |revision| TaskReviewRead {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
        };
        submit(&hub, "giver", "first report");
        let key = format!("p/{task}");
        // ADR-0125 Amendment E: words that do not go with a decision are refused with it, not dropped from it.
        let mut words = decide(1, TaskReviewDecision::Accept);
        words.return_note = "The test for an empty list is missing.".into();
        let e = hub.task_review_decide("owner", &words, 15).unwrap_err();
        assert_eq!(e.code, agora_protocol::ErrorCode::ProtocolInvalidMessage);
        assert!(!hub.view().0.tasks[&key].done);
        assert_eq!(
            hub.view().0.task_reviews.get(&key).map(|r| r.state()),
            Some(agora_protocol::v1::TaskReviewState::Pending)
        );
        emit_node_event(
            &hub,
            "receiver",
            2,
            Body::TaskChanged(agora_protocol::v1::TaskChanged {
                project_id: "p".into(),
                task_id: task.clone(),
                title: "colliding local task".into(),
                claimed_by_agent_id: "a".into(),
                done: true,
                owner_redacted: false,
                flow_run: None,
                reviews: None,
            }),
        );
        let (view, pos) = hub.view();
        assert_eq!(view.task_reviews[&key].state(), TaskReviewState::Pending);
        assert_eq!(view.tasks[&key].owner, "giver/a");
        assert_eq!(view.tasks[&key].title, "handoff");
        assert!(!view.tasks[&key].done);
        let snapshot = crate::server::snapshot_of(&view, pos);
        assert_eq!(snapshot.review_enabled_project_ids, ["p"]);
        let legacy = snapshot.tasks.iter().find(|t| t.task_id == task).unwrap();
        assert!(!legacy.done);
        assert_eq!(legacy.claimed_by_agent_id, "giver/a");
        // ADR-0195: the report waits in Review, so the task that depends on it can be started (accepting it waits for the report).
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            json!({"task_id": dependent}),
        ));
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, Vec::new(), 20).unwrap()
            })
            .collect();
        assert_eq!(
            hub.view().0.task_reviews[&key].state(),
            TaskReviewState::Pending
        );
        let report = hub.task_review_read(&read(1), None, 22).unwrap();
        assert_eq!(report.summary, "first report");
        assert_eq!(report.refs, ["test:result"]);
        let scope =
            |grant: &str| crate::scope::Scope::from_view([grant.into()].into(), &hub.view().0);
        let giver_scope = scope("giver/p");
        let receiver_scope = scope("receiver/p");
        assert_eq!(
            hub.task_review_read(&read(1), Some(&giver_scope), 22)
                .unwrap(),
            report
        );
        assert_eq!(
            hub.task_review_read(&read(1), Some(&receiver_scope), 22)
                .unwrap(),
            Default::default()
        );
        let other_project_on_reporter_machine = crate::scope::Scope::from_view(
            ["receiver/p".into(), "giver/other".into()].into(),
            &hub.view().0,
        );
        assert_eq!(
            hub.task_review_read(&read(1), Some(&other_project_on_reporter_machine), 22)
                .unwrap(),
            Default::default()
        );
        let denied = scope("giver/other");
        for task_id in [task.clone(), "t-missing".into()] {
            let req = TaskReviewRead { task_id, ..read(1) };
            assert_eq!(
                hub.task_review_read(&req, Some(&denied), 22)
                    .unwrap_err()
                    .code,
                agora_protocol::ErrorCode::AuthForbidden
            );
        }
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TRIGGER refuse_review BEFORE INSERT ON settings WHEN NEW.key = 'board.p' BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
        assert_eq!(
            hub.task_review_decide("owner", &decide(1, TaskReviewDecision::Return), 23)
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::Internal
        );
        assert_eq!(
            hub.view().0.task_reviews[&key].state(),
            TaskReviewState::Pending
        );
        connection
            .execute_batch("DROP TRIGGER refuse_review;")
            .unwrap();
        let first_decision = decide(1, TaskReviewDecision::Return);
        hub.task_review_decide("owner", &first_decision, 24)
            .unwrap();
        assert!(hub.view().0.tasks[&key].owner.is_empty());
        let returned_at = hub.view().1;
        hub.task_review_decide("owner", &first_decision, 25)
            .unwrap();
        assert_eq!(hub.view().1, returned_at);
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            json!({"task_id": task}),
        ));
        assert_eq!(
            hub.task_review_read(&read(1), Some(&giver_scope), 26)
                .unwrap(),
            report
        );
        assert_eq!(
            hub.task_review_read(&read(1), Some(&receiver_scope), 26)
                .unwrap(),
            Default::default()
        );
        submit(&hub, "receiver", "second report");
        assert_eq!(
            hub.task_review_decide("owner", &first_decision, 27)
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::TaskReviewStale
        );
        assert_eq!(
            hub.task_review_read(&read(1), None, 28).unwrap_err().code,
            agora_protocol::ErrorCode::TaskReviewStale
        );
        let accept = decide(2, TaskReviewDecision::Accept);
        let other = decide(2, TaskReviewDecision::Return);
        // Both calls use the same report revision. Exactly one decision can commit.
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| hub.task_review_decide("owner", &accept, 29));
            let b = hub.task_review_decide("owner", &other, 30);
            (a.join().unwrap(), b)
        });
        assert_ne!(a.is_ok(), b.is_ok());
        a.or(b).unwrap();
        let (accepted_revision, accepted_text) = if hub.view().0.tasks[&key].done {
            (2, "second report")
        } else {
            assert!(hub.view().0.tasks[&key].owner.is_empty());
            board_result(call_task_board(
                &hub,
                "giver",
                "task_claim",
                json!({"task_id": task}),
            ));
            submit(&hub, "giver", "third report");
            hub.task_review_decide("owner", &decide(3, TaskReviewDecision::Accept), 31)
                .unwrap();
            (3, "third report")
        };
        // The dependent kept its claim through the report's decision, whichever it was (a returned report holds back only an open one).
        assert!(!hub.view().0.tasks[&format!("p/{dependent}")]
            .owner
            .is_empty());
        let state = hub.view().0.task_reviews[&key].state();
        drop(connection);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert_eq!(hub.view().0.task_reviews[&key].state(), state);
        assert_eq!(
            hub.task_review_read(&read(accepted_revision), None, 32)
                .unwrap()
                .summary,
            accepted_text
        );
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0163 Amendment A: the owner marks a claimed task done (its claim ends as on Take back, a stale claim revision is refused and
    /// changes nothing, its former holder's report is refused) and sends an open one to review, decided after a restart like any review.
    #[test]
    fn a_person_marks_a_task_done_or_sends_one_to_review_and_both_outlive_a_restart() {
        use agora_protocol::v1::{
            board_edit::Edit, BoardEdit, BoardTaskFinish, BoardTaskReopen, TaskFinishTarget,
            TaskHistoryKind as Kind, TaskRead, TaskReviewDecide, TaskReviewDecision,
            TaskReviewState,
        };
        use agora_protocol::ErrorCode;
        use serde_json::json;
        let (hub, path) = hub_on_file("board-finish");
        let (task, _links) = stage_handoff(&hub, Vec::new());
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(15).unwrap();
        let edit = |hub: &Hub, edit| {
            hub.board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(edit),
                },
                30,
            )
        };
        let finish = |task: &str, target: TaskFinishTarget, claim_revision, reason: &str| {
            Edit::Finish(BoardTaskFinish {
                task_id: task.into(),
                target: target as i32,
                claim_revision,
                reason: reason.into(),
                authorization: None,
            })
        };
        let read = |hub: &Hub, task: &str| {
            hub.task_read(
                &TaskRead {
                    project_id: "p".into(),
                    task_id: task.into(),
                },
                None,
                31,
            )
            .unwrap()
        };
        let revision = read(&hub, &task).claim_revision;
        assert_ne!(revision, 0);
        let before = hub.view().1;
        for stale in [0, revision + 1] {
            let e = edit(&hub, finish(&task, TaskFinishTarget::Done, stale, "")).unwrap_err();
            assert_eq!(e.code, ErrorCode::TaskFinishStale);
        }
        assert_eq!(hub.view().1, before, "a refused move changes nothing");
        edit(
            &hub,
            finish(&task, TaskFinishTarget::Done, revision, "fixed by hand"),
        )
        .unwrap();
        let key = format!("p/{task}");
        let (view, _) = hub.view();
        assert!(view.tasks[&key].done && view.tasks[&key].owner.is_empty());
        let last = read(&hub, &task).history.last().cloned().unwrap();
        assert_eq!(
            (last.kind(), last.actor_user_id.as_str(), last.text.as_str()),
            (Kind::MarkedDone, "owner", "fixed by hand")
        );
        assert!(last.actor_agent_id.is_empty());
        let late = call_task_board(
            &hub,
            "giver",
            "task_complete",
            json!({"task_id": task, "summary": "late"}),
        );
        assert!(matches!(
            late.verdict,
            crate::board::Verdict::Done { is_error: true, .. }
        ));

        let other = board_result(call_task_board(
            &hub,
            "giver",
            "task_create",
            json!({"title": "copy"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        // An open task is moved with no claim revision; one named is stale.
        let e = edit(&hub, finish(&other, TaskFinishTarget::Review, 7, "")).unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskFinishStale);
        edit(
            &hub,
            finish(&other, TaskFinishTarget::Review, 0, "please check"),
        )
        .unwrap();
        let other_key = format!("p/{other}");
        let review = hub.view().0.task_reviews[&other_key].clone();
        assert_eq!(
            (
                review.state(),
                review.reported_by_user_id.as_str(),
                review.reporting_agent_id.as_str()
            ),
            (TaskReviewState::Pending, "owner", "")
        );
        // One row for the move, never an agent's completion.
        let kinds: Vec<_> = read(&hub, &other)
            .history
            .iter()
            .map(|entry| entry.kind())
            .collect();
        assert_eq!(kinds, [Kind::Created, Kind::SentToReview]);
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        for node in ["giver", "receiver"] {
            hub.board_join_settled(node, "p");
            hub.node_link_opened(node, Vec::new(), 40).unwrap();
        }
        hub.task_review_decide(
            "owner",
            &TaskReviewDecide {
                project_id: "p".into(),
                task_id: other.clone(),
                report_revision: 1,
                decision: TaskReviewDecision::Accept as i32,
                return_note: String::new(),
            },
            41,
        )
        .unwrap();
        let (view, _) = hub.view();
        assert!(view.tasks[&other_key].done && view.tasks[&other_key].owner.is_empty());
        // The restored board kept the task marked done: it reopens as a done task does.
        edit(
            &hub,
            Edit::Reopen(BoardTaskReopen {
                task_id: task.clone(),
                stage: 0,
            }),
        )
        .unwrap();
        assert!(!hub.view().0.tasks[&key].done);
        remove_db(&path);
    }

    /// t-6485 (F2703): every edit a person makes of a Review board, and each decision of a report, is read back after a hub restart:
    /// a decided report stays with its task as the person reopens it or marks it done (protocol.md), and a board holding one is
    /// never refused whole.
    #[test]
    fn every_edit_of_a_review_board_is_read_back_after_a_hub_restart() {
        use agora_protocol::v1::{
            board_edit::Edit, BoardEdit, BoardTaskArchive, BoardTaskChange, BoardTaskCreate,
            BoardTaskFinish, BoardTaskPlace, BoardTaskReopen, TaskFinishTarget, TaskRead,
            TaskReviewDecide, TaskReviewDecision, TaskStage,
        };
        let (hub, path) = hub_on_file("board-every-edit");
        let (claimed, _links) = stage_handoff(&hub, Vec::new());
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(15).unwrap();
        let edit = |hub: &Hub, edit| {
            hub.board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(edit),
                },
                30,
            )
            .unwrap()
        };
        let read = |hub: &Hub, id: &str| {
            hub.task_read(
                &TaskRead {
                    project_id: "p".into(),
                    task_id: id.into(),
                },
                None,
                31,
            )
        };
        let decide = |hub: &Hub, id: &str, report_revision, decision: TaskReviewDecision| {
            hub.task_review_decide(
                "owner",
                &TaskReviewDecide {
                    project_id: "p".into(),
                    task_id: id.into(),
                    report_revision,
                    decision: decision as i32,
                    return_note: String::new(),
                },
                32,
            )
            .unwrap();
        };
        let finish = |id: &str, target: TaskFinishTarget, claim_revision| {
            Edit::Finish(BoardTaskFinish {
                task_id: id.into(),
                target: target as i32,
                claim_revision,
                reason: "by hand".into(),
                authorization: None,
            })
        };
        let reopen = |id: &str| {
            Edit::Reopen(BoardTaskReopen {
                task_id: id.into(),
                stage: TaskStage::Todo as i32,
            })
        };
        let mut at = 40;
        let mut restart = |hub: Hub, ids: &[&str], step: &str| {
            drop(hub);
            at += 1;
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            hub.refresh_task_review_projects(at).unwrap();
            for node in ["giver", "receiver"] {
                hub.board_join_settled(node, "p");
                hub.node_link_opened(node, Vec::new(), at).unwrap();
            }
            for id in ids {
                assert!(read(&hub, id).is_ok(), "{step}: {id} is read back");
            }
            hub
        };
        let a = edit(
            &hub,
            Edit::Create(BoardTaskCreate {
                title: "first".into(),
                stage: TaskStage::Todo as i32,
                ..Default::default()
            }),
        );
        let b = edit(
            &hub,
            Edit::Create(BoardTaskCreate {
                title: "second".into(),
                ..Default::default()
            }),
        );
        edit(
            &hub,
            Edit::Change(BoardTaskChange {
                task_id: a.clone(),
                title: Some("first, renamed".into()),
                stage: Some(TaskStage::Unspecified as i32),
                ..Default::default()
            }),
        );
        edit(
            &hub,
            Edit::Place(BoardTaskPlace {
                task_id: b.clone(),
                before_task_id: a.clone(),
            }),
        );
        for archived in [true, false] {
            edit(
                &hub,
                Edit::Archive(BoardTaskArchive {
                    task_id: b.clone(),
                    archived,
                }),
            );
        }
        let ids = [claimed.as_str(), a.as_str(), b.as_str()];
        let hub = restart(hub, &ids, "create, change, place, archive");
        // Sent to review by the person, accepted, reopened (F2703).
        edit(&hub, finish(&a, TaskFinishTarget::Review, 0));
        decide(&hub, &a, 1, TaskReviewDecision::Accept);
        let hub = restart(hub, &ids, "accepted");
        edit(&hub, reopen(&a));
        let hub = restart(hub, &ids, "an accepted task reopened");
        // Sent again, returned, marked done, reopened.
        edit(&hub, finish(&a, TaskFinishTarget::Review, 0));
        decide(&hub, &a, 2, TaskReviewDecision::Return);
        let hub = restart(hub, &ids, "returned");
        edit(&hub, finish(&a, TaskFinishTarget::Done, 0));
        let hub = restart(hub, &ids, "a returned task marked done");
        edit(&hub, reopen(&a));
        let hub = restart(hub, &ids, "reopened again");
        // The agent's claimed task, marked done and reopened.
        let revision = read(&hub, &claimed).unwrap().claim_revision;
        edit(&hub, finish(&claimed, TaskFinishTarget::Done, revision));
        edit(&hub, reopen(&claimed));
        let hub = restart(hub, &ids, "a claimed task marked done and reopened");
        let (view, _) = hub.view();
        assert!(!view.tasks[&format!("p/{a}")].done);
        assert!(!view.tasks[&format!("p/{claimed}")].done);
        drop(hub);
        remove_db(&path);
    }

    /// An agent's accepted report stays with its task as the person reopens it and marks it done by hand: the board is read back.
    #[test]
    fn an_accepted_task_reopened_and_marked_done_by_hand_is_read_back() {
        use agora_protocol::v1::{
            board_edit::Edit, BoardEdit, BoardTaskFinish, BoardTaskReopen, TaskFinishTarget,
            TaskRead, TaskReviewDecide, TaskReviewDecision, TaskReviewState,
        };
        let (hub, path) = hub_on_file("board-accepted-by-hand");
        let (task, _links) = stage_handoff(&hub, Vec::new());
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(15).unwrap();
        board_result(call_task_board(
            &hub,
            "giver",
            "task_complete",
            serde_json::json!({ "task_id": task, "summary": "done" }),
        ));
        hub.task_review_decide(
            "owner",
            &TaskReviewDecide {
                project_id: "p".into(),
                task_id: task.clone(),
                report_revision: 1,
                decision: TaskReviewDecision::Accept as i32,
                return_note: String::new(),
            },
            30,
        )
        .unwrap();
        for edit in [
            Edit::Reopen(BoardTaskReopen {
                task_id: task.clone(),
                stage: 0,
            }),
            Edit::Finish(BoardTaskFinish {
                task_id: task.clone(),
                target: TaskFinishTarget::Done as i32,
                ..Default::default()
            }),
        ] {
            let edit = BoardEdit {
                project_id: "p".into(),
                edit: Some(edit),
            };
            hub.board_edit("owner", edit, 31).unwrap();
        }
        let review = |hub: &Hub| {
            let kept = hub.view().0.task_reviews[&format!("p/{task}")].clone();
            (kept.state(), kept.reporting_agent_id)
        };
        let accepted = (TaskReviewState::Accepted, "giver/a".to_string());
        assert_eq!(review(&hub), accepted);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        hub.refresh_task_review_projects(40).unwrap();
        for node in ["giver", "receiver"] {
            hub.board_join_settled(node, "p");
            hub.node_link_opened(node, Vec::new(), 40).unwrap();
        }
        let read = TaskRead {
            project_id: "p".into(),
            task_id: task.clone(),
        };
        hub.task_read(&read, None, 41).unwrap();
        assert!(hub.view().0.tasks[&format!("p/{task}")].done);
        assert_eq!(review(&hub), accepted);
        drop(hub);
        remove_db(&path);
    }

    fn restart_receiver(hub: &Hub, evidence: &[u8]) {
        use agora_protocol::v1::{CheckoutDiscovered, RetainedAgentRun};
        for node in ["giver", "receiver"] {
            emit_node_event(
                hub,
                node,
                2,
                Body::CheckoutDiscovered(CheckoutDiscovered {
                    project_id: "p".into(),
                    node_id: node.into(),
                    checkout_id: "checkout".into(),
                    ..Default::default()
                }),
            );
        }
        emit_node_event(
            hub,
            "receiver",
            3,
            Body::NodeOnline(NodeOnline {
                node_id: "receiver".into(),
                retained_agent_runs: evidence
                    .iter()
                    .map(|byte| RetainedAgentRun {
                        agent_id: "a".into(),
                        run_id: vec![*byte; 16],
                    })
                    .collect(),
                ..Default::default()
            }),
        );
    }

    fn restart_receiver_agent(hub: &Hub, run: u8) {
        let started = Event::decode(agent("receiver", 4, "a").as_slice()).unwrap();
        let Some(Body::AgentStarted(mut a)) = started.body else {
            panic!("expected start")
        };
        a.run_id = vec![run; 16];
        a.same_process = run == 2;
        emit_node_event(hub, "receiver", 4, Body::AgentStarted(a));
    }

    #[test]
    fn handoff_claim_survives_holder_restart_and_lazy_board_restore() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let cap = vec![TASK_HANDOFF_V1.into()];
        let (hub, path) = hub_on_file("handoff-holder-restart");
        let (id, _links) = stage_handoff(&hub, cap.clone());
        board_result(transfer(&hub, &id));
        let ordinary = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({"title": "ordinary"}),
        ));
        let ordinary = ordinary["task_id"].as_str().unwrap();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            serde_json::json!({"task_id": ordinary}),
        ));
        restart_receiver(&hub, &[2]);
        assert_eq!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
        // ADR-0124 Amendment A: an ordinary claim of the run the holder kept is kept too.
        assert_eq!(
            hub.view().0.tasks[&format!("p/{ordinary}")].owner,
            "receiver/a"
        );
        assert!(hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .is_empty());
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, cap.clone(), 10).unwrap()
            })
            .collect();
        assert!(!hub.boards.has("p"));
        let rows = board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|t| t["task_id"] == id && t["owner"] == "receiver/a"),
            "{rows}"
        );
        let refused = call_task_board(
            &hub,
            "giver",
            "task_claim",
            serde_json::json!({"task_id": id}),
        );
        assert!(matches!(
            refused.verdict,
            crate::board::Verdict::Done { is_error: true, .. }
        ));
        assert!(!hub.view().0.agents["receiver/a"].running);
        restart_receiver_agent(&hub, 2);
        let pending = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        assert!(hub
            .settle_handoff(
                &pending,
                &crate::handoff::Attempt::Delivered,
                crate::server::now_ms()
            )
            .unwrap());
        assert_eq!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
        drop(hub);
        remove_db(&path);
    }

    /// t-6322 (ADR-0167 Amendment B, step 2b-2b): a task handed on the shared board to an agent that ended by itself and that its node
    /// says is dormant (`resume`) is kept for it while it is dormant and after its node resumes it for mail (its new run carries it),
    /// also after the hub's event log is replayed by a restart; a run started after a person's stop carries nothing.
    #[test]
    fn a_task_handed_to_a_dormant_agent_is_kept_through_its_resume_and_a_hub_restart() {
        use agora_protocol::handshake::{MESH_REACH_V1, TASK_HANDOFF_V1};
        use agora_protocol::v1::{AgentExited, AgentReachChanged};
        let cap = vec![TASK_HANDOFF_V1.into(), MESH_REACH_V1.into()];
        let (hub, path) = hub_on_file("dormant-carry");
        let (id, _links) = stage_handoff(&hub, cap.clone());
        let started = |hub: &Hub, seq: u64, run: u8| {
            let mut ev = Event::decode(agent("receiver", seq, "a").as_slice()).unwrap();
            let Some(Body::AgentStarted(a)) = ev.body.as_mut() else {
                panic!("expected an agent start");
            };
            a.run_id = vec![run; 16];
            let support = support();
            let mut session = open_session(hub, &support, "receiver");
            hub.ingest(&mut session, &ev.encode_to_vec()).unwrap();
        };
        let owner = |hub: &Hub| {
            let rows = board_result(call_task_board(
                hub,
                "giver",
                "task_list",
                serde_json::json!({}),
            ));
            rows.as_array()
                .unwrap()
                .iter()
                .find(|t| t["task_id"] == id)
                .map(|t| t["owner"].clone())
                .unwrap()
        };
        // The receiver's run ends by itself; its node keeps it dormant and says so.
        emit_node_event(
            &hub,
            "receiver",
            2,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        );
        emit_node_event(
            &hub,
            "receiver",
            3,
            Body::AgentReachChanged(AgentReachChanged {
                agent_id: "a".into(),
                reach: agora_mesh::broker::REACH_RESUME.into(),
                reason: String::new(),
            }),
        );
        assert!(hub.view().0.agents["receiver/a"].dormant());
        board_result(transfer(&hub, &id));
        assert_eq!(owner(&hub), "receiver/a", "held for it while dormant");
        assert_eq!(owner(&hub), "receiver/a", "and at the board's next look");
        // Resumed for mail: a new run, which carries it.
        started(&hub, 4, 9);
        assert!(hub.view().0.agents["receiver/a"].carried_since.is_some());
        assert_eq!(owner(&hub), "receiver/a", "carried into the resumed run");
        drop(hub);
        // The hub starts again: the same owner from the replayed log.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, cap.clone(), 10).unwrap()
            })
            .collect();
        assert!(
            hub.view().0.agents["receiver/a"].carried_since.is_some(),
            "rebuilt from the log"
        );
        assert_eq!(owner(&hub), "receiver/a", "after a hub restart");
        // A person stops it; a later run carries nothing, and the task goes back.
        emit_node_event(
            &hub,
            "receiver",
            5,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: i32::MIN,
                ..Default::default()
            }),
        );
        started(&hub, 6, 10);
        assert!(hub.view().0.agents["receiver/a"].carried_since.is_none());
        assert_eq!(owner(&hub), serde_json::Value::Null, "{}", owner(&hub));
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn a_delivered_handoff_keeps_its_claim_after_the_restart_is_replayed() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let cap = vec![TASK_HANDOFF_V1.into()];
        let (hub, path) = hub_on_file("handoff-claim-after-delivery");
        let (id, _links) = stage_handoff(&hub, cap.clone());
        board_result(transfer(&hub, &id));
        let now = crate::server::now_ms();
        let pending = hub.pending_handoffs(now, |_| true, 1).pop().unwrap();
        restart_receiver(&hub, &[2]);
        assert!(!hub
            .settle_handoff(&pending, &crate::handoff::Attempt::Delivered, now)
            .unwrap());
        restart_receiver_agent(&hub, 2);
        assert!(hub
            .settle_handoff(&pending, &crate::handoff::Attempt::Delivered, now)
            .unwrap());
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, cap.clone(), 10).unwrap()
            })
            .collect();
        let rows = board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(rows[0]["owner"], "receiver/a");
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0124 Amendment A (the maintainer's decision of 2026-11-29): a claim of a run its node says the holder kept stays its own
    /// through the node's restart (no other agent can take it meanwhile) and after the same run is announced again; it is given back
    /// when that run ends, and at once when the evidence is missing, ambiguous or names another run, or another run takes the id.
    #[test]
    fn an_ordinary_claim_of_a_kept_run_survives_its_nodes_restart_until_that_run_ends() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::AgentExited;
        let claimed = |hub: &Hub| {
            let made = board_result(call_task_board(
                hub,
                "receiver",
                "task_create",
                serde_json::json!({"title": "mine"}),
            ));
            let task = made["task_id"].as_str().unwrap().to_string();
            board_result(call_task_board(
                hub,
                "receiver",
                "task_claim",
                serde_json::json!({"task_id": task}),
            ));
            task
        };
        let owner = |hub: &Hub, task: &str| hub.view().0.tasks[&format!("p/{task}")].owner.clone();
        // The holder kept the run (evidence [2], the receiver's run): kept through the restart and the same run's announcement.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let task = claimed(&hub);
        restart_receiver(&hub, &[2]);
        assert_eq!(owner(&hub, &task), "receiver/a");
        let taken = call_task_board(
            &hub,
            "giver",
            "task_claim",
            serde_json::json!({"task_id": task}),
        );
        assert!(
            matches!(
                taken.verdict,
                crate::board::Verdict::Done { is_error: true, .. }
            ),
            "nobody else takes it meanwhile"
        );
        restart_receiver_agent(&hub, 2);
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(owner(&hub, &task), "receiver/a");
        // That run ends: the claim is given back.
        emit_node_event(
            &hub,
            "receiver",
            5,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        );
        // As for any agent that ends, the board gives its claims back when it next looks (its next call syncs the agents).
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(owner(&hub, &task), "", "the kept run ended");
        // The kept run ends before it was announced again (not on the board then): given back at once.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let task = claimed(&hub);
        restart_receiver(&hub, &[2]);
        assert_eq!(owner(&hub, &task), "receiver/a");
        emit_node_event(
            &hub,
            "receiver",
            4,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 1,
                ..Default::default()
            }),
        );
        assert_eq!(
            owner(&hub, &task),
            "",
            "the kept run ended before its announcement"
        );
        // Missing, ambiguous or other evidence, or another run taking the id: given back as before.
        for (evidence, new_run) in [(&[][..], 2), (&[2, 9][..], 2), (&[9][..], 2), (&[2][..], 9)] {
            let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
            let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            let task = claimed(&hub);
            restart_receiver(&hub, evidence);
            restart_receiver_agent(&hub, new_run);
            board_result(call_task_board(
                &hub,
                "giver",
                "task_list",
                serde_json::json!({}),
            ));
            assert_eq!(owner(&hub, &task), "", "{evidence:?}/{new_run}");
        }
    }

    /// `lease_acquire` on `path` as `node`'s agent `a`: its lease id, or the error code the board answered.
    fn lease_try(hub: &Hub, node: &str, path: &str) -> Result<String, String> {
        let answer = call_task_board(
            hub,
            node,
            "lease_acquire",
            serde_json::json!({"paths": [path], "ttl_s": 300}),
        );
        match answer.verdict {
            crate::board::Verdict::Done {
                result,
                is_error: false,
            } => Ok(
                agora_mesh::mcp::tool_result_value(&result).unwrap()["lease_id"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            ),
            crate::board::Verdict::Done { result, .. } => {
                let text = result.to_string();
                Err(["lease.held", "lease.not_found", "agent.not_found"]
                    .into_iter()
                    .find(|code| text.contains(code))
                    .unwrap_or("other")
                    .to_string())
            }
            other => Err(format!("{other:?}")),
        }
    }

    /// ADR-0124 Amendment B (t-3451): a lease of a run its node says the holder kept stays on the board through the node's restart (no
    /// other agent takes the path meanwhile), keeps its id after the same run is announced again (the agent releases it with the id it
    /// was given), and goes back when that run ends, at once when it ends before it was announced again, and at the node's start when
    /// the evidence is missing, ambiguous or names another run, or another run takes the id.
    #[test]
    fn a_lease_of_a_kept_run_survives_its_nodes_restart_until_that_run_ends() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::AgentExited;
        let exited = |hub: &Hub, seq: u64| {
            emit_node_event(
                hub,
                "receiver",
                seq,
                Body::AgentExited(AgentExited {
                    agent_id: "a".into(),
                    exit_code: 0,
                    ..Default::default()
                }),
            )
        };
        // Kept: refused to the other machine's agent through the restart and the announcement; released by its own id.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let lease = lease_try(&hub, "receiver", "src/held.rs").unwrap();
        restart_receiver(&hub, &[2]);
        assert_eq!(hub.view().0.leases.len(), 1, "the window still sees it");
        assert_eq!(
            lease_try(&hub, "giver", "src/held.rs"),
            Err("lease.held".into())
        );
        restart_receiver_agent(&hub, 2);
        assert_eq!(
            lease_try(&hub, "giver", "src/held.rs"),
            Err("lease.held".into())
        );
        board_result(call_task_board(
            &hub,
            "receiver",
            "lease_release",
            serde_json::json!({"lease_id": lease}),
        ));
        assert!(lease_try(&hub, "giver", "src/held.rs").is_ok());

        // Kept, announced again, then that run ends: given back.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        lease_try(&hub, "receiver", "src/held.rs").unwrap();
        restart_receiver(&hub, &[2]);
        restart_receiver_agent(&hub, 2);
        assert_eq!(
            lease_try(&hub, "giver", "src/held.rs"),
            Err("lease.held".into())
        );
        exited(&hub, 5);
        assert!(
            lease_try(&hub, "giver", "src/held.rs").is_ok(),
            "the kept run ended"
        );

        // The kept run ends before it was announced again: given back at once, the window told without a board call.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        lease_try(&hub, "receiver", "src/held.rs").unwrap();
        restart_receiver(&hub, &[2]);
        exited(&hub, 4);
        assert!(hub.view().0.leases.is_empty(), "given back at once");
        assert!(lease_try(&hub, "giver", "src/held.rs").is_ok());

        // Missing, ambiguous or other evidence, or another run taking the id: given back, and the new run inherits nothing.
        for (evidence, new_run) in [(&[][..], 2), (&[2, 9][..], 2), (&[9][..], 2), (&[2][..], 9)] {
            let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
            let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            lease_try(&hub, "receiver", "src/held.rs").unwrap();
            restart_receiver(&hub, evidence);
            restart_receiver_agent(&hub, new_run);
            assert!(
                lease_try(&hub, "giver", "src/held.rs").is_ok(),
                "{evidence:?}/{new_run}"
            );
        }

        // Forgotten while it waited: keeps nothing.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        lease_try(&hub, "receiver", "src/held.rs").unwrap();
        restart_receiver(&hub, &[2]);
        hub.forget_agent("receiver/a", crate::server::now_ms())
            .unwrap();
        assert!(
            lease_try(&hub, "giver", "src/held.rs").is_ok(),
            "a forgotten agent keeps nothing"
        );
    }

    /// ADR-0210 section 7: an agent a pause stopped keeps its task and its lock, over its machine's restart and this hub's, and its next run
    /// goes on with both by the ids it was given. The lock ends two hours after the stop and the task goes back after seven days; a stop
    /// that is no pause's gives both back.
    #[test]
    fn a_paused_agent_keeps_its_task_and_its_lock_and_its_next_run_goes_on_with_them() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::{AgentExited, NodeOnline};
        let support = support();
        let say = |hub: &Hub, seq: u64, at_ms: u64, body: Body| {
            let mut session = open_session(hub, &support, "receiver");
            let event = Event {
                producer_id: "receiver".into(),
                seq,
                at_ms,
                body: Some(body),
            };
            hub.ingest(&mut session, &event.encode_to_vec()).unwrap();
        };
        let stopped = |paused: bool| {
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: i32::MIN,
                restartable: true,
                resumable: true,
                paused,
                pause_id: if paused { "p-1".into() } else { String::new() },
            })
        };
        let held = |hub: &Hub| {
            let create = serde_json::json!({"title": "mine"});
            let made = board_result(call_task_board(hub, "receiver", "task_create", create));
            let task = made["task_id"].as_str().unwrap().to_string();
            let claim = serde_json::json!({"task_id": task});
            board_result(call_task_board(hub, "receiver", "task_claim", claim));
            (task, lease_try(hub, "receiver", "src/held.rs").unwrap())
        };
        // Any call of another agent brings the board up to what the view says.
        let look = |hub: &Hub, task: &str| {
            let _ = call_task_board(hub, "giver", "task_list", serde_json::json!({}));
            hub.view().0.tasks[&format!("p/{task}")].owner.clone()
        };
        let refused = Err("lease.held".to_string());
        let now = crate::server::now_ms;

        let (hub, path) = hub_on_file("paused-holds");
        let (_, links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let (task, lease) = held(&hub);
        let before = now();
        say(&hub, 2, now(), stopped(true));
        assert_eq!(look(&hub, &task), "receiver/a");
        assert_eq!(lease_try(&hub, "giver", "src/held.rs"), refused);
        let ends = |hub: &Hub| {
            let leases: Vec<u64> = hub.view().0.leases.values().map(|l| l.2).collect();
            assert_eq!(leases.len(), 1);
            leases[0]
        };
        let (two_hours, end) = (2 * 60 * 60 * 1000, ends(&hub));
        assert!((before + two_hours..=now() + two_hours).contains(&end));
        // Said again by a resync, it does not begin anew.
        say(&hub, 3, now(), stopped(true));
        assert_eq!(ends(&hub), end);
        let start = NodeOnline {
            node_id: "receiver".into(),
            ..Default::default()
        };
        say(&hub, 4, now(), Body::NodeOnline(start));
        assert_eq!(look(&hub, &task), "receiver/a");
        assert_eq!(lease_try(&hub, "giver", "src/held.rs"), refused);
        drop(links);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, vec![TASK_HANDOFF_V1.into()], 10)
                    .unwrap()
            })
            .collect();
        assert_eq!(look(&hub, &task), "receiver/a");
        assert_eq!(lease_try(&hub, "giver", "src/held.rs"), refused);
        assert_eq!(ends(&hub), end);
        let started = Event::decode(agent("receiver", 5, "a").as_slice()).unwrap();
        let Some(Body::AgentStarted(mut a)) = started.body else {
            panic!("expected start")
        };
        a.run_id = vec![9; 16];
        say(&hub, 5, now(), Body::AgentStarted(a));
        assert_eq!(look(&hub, &task), "receiver/a");
        assert_eq!(lease_try(&hub, "giver", "src/held.rs"), refused);
        let release = serde_json::json!({"lease_id": lease});
        board_result(call_task_board(&hub, "receiver", "lease_release", release));
        assert!(lease_try(&hub, "giver", "src/held.rs").is_ok());
        say(&hub, 6, now(), stopped(false));
        assert_eq!(look(&hub, &task), "", "that run was stopped, not paused");
        drop(hub);
        remove_db(&path);

        // A stop that is no pause's, and one of a pause of more than seven days ago.
        for (paused, days) in [(false, 0), (true, 8)] {
            let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
            let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            let (task, _) = held(&hub);
            say(&hub, 2, now() - days * 24 * 60 * 60 * 1000, stopped(paused));
            assert_eq!(look(&hub, &task), "", "{days}");
        }
    }

    /// ADR-0040 decision 3 (t-3451): a lease on an ordinary shared board keeps its id across a hub restart, so its holder releases it
    /// by the id it was given (before, the restored lease had a new id and the release answered `lease.not_found`).
    #[test]
    fn a_lease_keeps_its_id_across_a_hub_restart() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let cap = vec![TASK_HANDOFF_V1.into()];
        let (hub, path) = hub_on_file("lease-id-hub-restart");
        let (_, _links) = stage_handoff(&hub, cap.clone());
        let lease = lease_try(&hub, "receiver", "src/held.rs").unwrap();
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, cap.clone(), 10).unwrap()
            })
            .collect();
        assert_eq!(
            lease_try(&hub, "giver", "src/held.rs"),
            Err("lease.held".into())
        );
        board_result(call_task_board(
            &hub,
            "receiver",
            "lease_release",
            serde_json::json!({"lease_id": lease}),
        ));
        assert!(lease_try(&hub, "giver", "src/held.rs").is_ok());
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0124 Amendment B with ADR-0040 decision 3: a kept run's lease stands on a board loaded after a hub restart that came after
    /// its node's restart, and goes back for a node restart with no evidence.
    #[test]
    fn a_lease_of_a_kept_run_survives_a_lazy_board_restore() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let cap = vec![TASK_HANDOFF_V1.into()];
        for (evidence, kept) in [(&[2][..], true), (&[][..], false)] {
            let (hub, path) = hub_on_file(&format!("kept-lease-restore-{kept}"));
            let (_, _links) = stage_handoff(&hub, cap.clone());
            let lease = lease_try(&hub, "receiver", "src/held.rs").unwrap();
            restart_receiver(&hub, evidence);
            drop(hub);

            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let _links: Vec<_> = ["giver", "receiver"]
                .into_iter()
                .map(|n| {
                    hub.board_join_settled(n, "p");
                    hub.node_link_opened(n, cap.clone(), 10).unwrap()
                })
                .collect();
            assert!(!hub.boards.has("p"));
            let tried = lease_try(&hub, "giver", "src/held.rs");
            if kept {
                assert_eq!(tried, Err("lease.held".into()));
                restart_receiver_agent(&hub, 2);
                assert_eq!(
                    lease_try(&hub, "giver", "src/held.rs"),
                    Err("lease.held".into())
                );
                // The agent releases it by the id it was given.
                board_result(call_task_board(
                    &hub,
                    "receiver",
                    "lease_release",
                    serde_json::json!({"lease_id": lease}),
                ));
                assert!(lease_try(&hub, "giver", "src/held.rs").is_ok());
            } else {
                let _ = lease;
                assert!(tried.is_ok(), "{tried:?}");
            }
            drop(hub);
            remove_db(&path);
        }
    }

    /// Review of ADR-0124 Amendment A: a kept claim of an agent forgotten while it waited for its restart goes back at the board's
    /// next look; and a kept claim given back while the store refuses the board stays where the view says (the board is put back),
    /// then goes back once the store takes it.
    #[test]
    fn a_kept_claim_goes_back_for_a_forgotten_agent_and_never_half_way_when_the_store_refuses() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::AgentExited;
        let claimed = |hub: &Hub| {
            let made = board_result(call_task_board(
                hub,
                "receiver",
                "task_create",
                serde_json::json!({"title": "mine"}),
            ));
            let task = made["task_id"].as_str().unwrap().to_string();
            board_result(call_task_board(
                hub,
                "receiver",
                "task_claim",
                serde_json::json!({"task_id": task}),
            ));
            task
        };
        let owner = |hub: &Hub, task: &str| hub.view().0.tasks[&format!("p/{task}")].owner.clone();
        let board_owner = |hub: &Hub, task: &str| {
            let rows = board_result(call_task_board(
                hub,
                "giver",
                "task_list",
                serde_json::json!({}),
            ));
            rows.as_array()
                .unwrap()
                .iter()
                .find(|t| t["task_id"] == task)
                .map(|t| t["owner"].as_str().unwrap_or("").to_string())
                .unwrap_or_default()
        };
        // Forgotten while it waited: given back at the next look.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let task = claimed(&hub);
        restart_receiver(&hub, &[2]);
        assert_eq!(owner(&hub, &task), "receiver/a");
        hub.forget_agent("receiver/a", crate::server::now_ms())
            .unwrap();
        assert_eq!(
            board_owner(&hub, &task),
            "",
            "a forgotten agent keeps nothing"
        );
        assert_eq!(owner(&hub, &task), "");

        // The store refuses the board when the kept run ends: nothing changes, in the board or the view; then it goes back.
        let (hub, path) = hub_on_file("kept-claim-store-refused");
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let task = claimed(&hub);
        restart_receiver(&hub, &[2]);
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER fail_board BEFORE INSERT ON settings WHEN NEW.key = 'board.p'
            BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        emit_node_event(
            &hub,
            "receiver",
            4,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 1,
                ..Default::default()
            }),
        );
        assert_eq!(owner(&hub, &task), "receiver/a", "the view kept it");
        other.execute_batch("DROP TRIGGER fail_board;").unwrap();
        assert_eq!(board_owner(&hub, &task), "", "given back once stored");
        assert_eq!(owner(&hub, &task), "");
        drop(other);
        drop(hub);
        remove_db(&path);
    }

    /// A run that ends and another run that takes the same local id with no board call between them: the new run inherits nothing
    /// (the board looks at the run, not only the id). The same run announced again keeps its claim.
    #[test]
    fn a_new_run_with_the_same_id_inherits_no_claim_even_without_a_board_call_between() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::AgentExited;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let made = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({"title": "mine"}),
        ));
        let task = made["task_id"].as_str().unwrap().to_string();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            serde_json::json!({"task_id": task}),
        ));
        emit_node_event(
            &hub,
            "receiver",
            2,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 1,
                ..Default::default()
            }),
        );
        let started = Event::decode(agent("receiver", 3, "a").as_slice()).unwrap();
        let Some(Body::AgentStarted(mut a)) = started.body else {
            panic!("expected start")
        };
        a.run_id = vec![9; 16];
        emit_node_event(&hub, "receiver", 3, Body::AgentStarted(a));
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(
            hub.view().0.tasks[&format!("p/{task}")].owner,
            "",
            "the new run took nothing over"
        );

        // The same, with the new run's first board call rolled back (the store refuses it): the board and the runs it recorded go
        // back together, so the next call still sees the new run as new (review of the change).
        let (hub, path) = hub_on_file("new-run-rollback");
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let made = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({"title": "mine"}),
        ));
        let task = made["task_id"].as_str().unwrap().to_string();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            serde_json::json!({"task_id": task}),
        ));
        emit_node_event(
            &hub,
            "receiver",
            2,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 1,
                ..Default::default()
            }),
        );
        let started = Event::decode(agent("receiver", 3, "a").as_slice()).unwrap();
        let Some(Body::AgentStarted(mut a)) = started.body else {
            panic!("expected start")
        };
        a.run_id = vec![9; 16];
        emit_node_event(&hub, "receiver", 3, Body::AgentStarted(a));
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER fail_board BEFORE INSERT ON settings WHEN NEW.key = 'board.p'
            BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        let refused = call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({"title": "refused"}),
        );
        assert!(
            !matches!(
                refused.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "the store refused it"
        );
        other.execute_batch("DROP TRIGGER fail_board;").unwrap();
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(
            hub.view().0.tasks[&format!("p/{task}")].owner,
            "",
            "the new run took nothing over after a rolled-back call"
        );
        drop(other);
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn handoff_claim_opens_for_missing_or_ambiguous_evidence_and_replaced_runs() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        for (evidence, new_run) in [(&[][..], 2), (&[2, 9][..], 2), (&[9][..], 2), (&[2][..], 9)] {
            let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
            let (id, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            board_result(transfer(&hub, &id));
            restart_receiver(&hub, evidence);
            restart_receiver_agent(&hub, new_run);
            assert!(
                hub.view().0.tasks[&format!("p/{id}")].owner.is_empty(),
                "{evidence:?}/{new_run}"
            );
        }
    }

    #[test]
    fn a_handoff_receipt_retries_failed_restart_cleanup_before_removing_its_run() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        for reopen in [false, true] {
            let (hub, path) = hub_on_file(if reopen {
                "handoff-restart-crash"
            } else {
                "handoff-restart-cleanup-failed"
            });
            let (id, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            board_result(transfer(&hub, &id));
            let ordinary = board_result(call_task_board(
                &hub,
                "receiver",
                "task_create",
                serde_json::json!({"title": "ordinary"}),
            ));
            let ordinary = ordinary["task_id"].as_str().unwrap();
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_claim",
                serde_json::json!({"task_id": ordinary}),
            ));
            let now = crate::server::now_ms();
            let pending = hub.pending_handoffs(now, |_| true, 1).pop().unwrap();
            let other = rusqlite::Connection::open(&path).unwrap();
            other
                .execute_batch(
                    "CREATE TRIGGER fail_board BEFORE INSERT ON settings WHEN NEW.key = 'board.p'
            BEGIN SELECT RAISE(ABORT, 'refused'); END;",
                )
                .unwrap();
            restart_receiver(&hub, &[]);
            restart_receiver_agent(&hub, 9);
            assert_eq!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
            assert!(hub
                .settle_handoff(&pending, &crate::handoff::Attempt::Delivered, now)
                .is_err());
            assert!(hub.store().setting(&pending.key()).unwrap().is_some());
            let hub = if reopen {
                drop(hub);
                Hub::open(SqliteStore::open(&path).unwrap()).unwrap()
            } else {
                hub
            };
            other.execute_batch("DROP TRIGGER fail_board;").unwrap();
            assert!(hub
                .settle_handoff(&pending, &crate::handoff::Attempt::Delivered, now)
                .unwrap());
            for task in [&id, ordinary] {
                assert!(hub.view().0.tasks[&format!("p/{task}")].owner.is_empty());
            }
            assert!(hub.store().setting(&pending.key()).unwrap().is_none());
            drop(other);
            drop(hub);
            remove_db(&path);
        }
    }

    fn person_takes_back(hub: &Hub, id: &str) {
        let claim_revision = hub.view().0.tasks[&format!("p/{id}")]
            .board_revision
            .unwrap();
        hub.task_take_back(
            "owner",
            &agora_protocol::v1::TaskTakeBack {
                project_id: "p".into(),
                task_id: id.into(),
                claim_revision,
                local_board_node_id: String::new(),
            },
            crate::server::now_ms(),
        )
        .unwrap();
    }

    /// The receiver's machine answers a hand-over late, or not at all: only the claim that hand-over made goes back to its giver.
    #[test]
    fn a_late_undo_of_a_hand_over_leaves_what_a_person_did_since() {
        let owner = |hub: &Hub, id: &str| hub.view().0.tasks[&format!("p/{id}")].owner.clone();
        let handed = || {
            let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
            let (id, links) = stage_handoff(&hub, Vec::new());
            let handoff = transfer(&hub, &id).handoff.unwrap();
            assert_eq!(owner(&hub, &id), "receiver/a");
            (hub, id, links, handoff)
        };
        let claim = |hub: &Hub, node: &str, id: &str| {
            board_result(call_task_board(
                hub,
                node,
                "task_claim",
                serde_json::json!({"task_id": id}),
            ));
        };
        let now = crate::server::now_ms;

        // Nothing happened since: the giver has it again.
        let (hub, id, _links, handoff) = handed();
        hub.board_revert(&handoff, now());
        assert_eq!(owner(&hub, &id), "giver/a");

        // A person took it back: it stays open.
        let (hub, id, _links, handoff) = handed();
        person_takes_back(&hub, &id);
        hub.board_revert(&handoff, now());
        assert_eq!(owner(&hub, &id), "", "the person's take-back stands");

        // The same agent claimed it again: that claim stands.
        let (hub, id, _links, handoff) = handed();
        person_takes_back(&hub, &id);
        claim(&hub, "receiver", &id);
        hub.board_revert(&handoff, now());
        assert_eq!(owner(&hub, &id), "receiver/a", "the newer claim stands");

        // Handed over a second time: the first one's undo does not touch it, its own does.
        let (hub, id, _links, first) = handed();
        person_takes_back(&hub, &id);
        claim(&hub, "giver", &id);
        let second = transfer(&hub, &id).handoff.unwrap();
        hub.board_revert(&first, now());
        assert_eq!(
            owner(&hub, &id),
            "receiver/a",
            "the second hand-over stands"
        );
        hub.board_revert(&second, now());
        assert_eq!(owner(&hub, &id), "giver/a");

        // The receiver gave it back itself: it stays open.
        let (hub, id, _links, handoff) = handed();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_release",
            serde_json::json!({"task_id": id, "reason": "not mine"}),
        ));
        hub.board_revert(&handoff, now());
        assert_eq!(owner(&hub, &id), "", "the receiver's own word stands");
    }

    /// ADR-0109: a hand-over kept for a machine that is away is not sent as new work after the person took the card back. One that was
    /// never sent has failed, for good; one that may have arrived is only not sent again, and a late receipt still counts.
    #[test]
    fn a_kept_hand_over_ends_when_a_person_takes_the_task_from_its_receiver() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::TaskHandoffDeliveryState as State;
        for (act, tried) in ["take back", "finish", "give", "transfer"]
            .into_iter()
            .flat_map(|act| [(act, false), (act, true)])
        {
            let (hub, path) = hub_on_file(&format!("kept-{}-{tried}", act.replace(' ', "-")));
            let (id, links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            board_result(transfer(&hub, &id));
            // Another card's hand-over is not touched.
            let other = board_result(call_task_board(
                &hub,
                "giver",
                "task_create",
                serde_json::json!({"title": "other"}),
            ))["task_id"]
                .as_str()
                .unwrap()
                .to_string();
            board_result(call_task_board(
                &hub,
                "giver",
                "task_claim",
                serde_json::json!({"task_id": other}),
            ));
            board_result(transfer(&hub, &other));
            let now = crate::server::now_ms();
            let kept = hub.pending_handoffs(now, |_| true, 9);
            assert_eq!(kept.len(), 2);
            let mine = kept.iter().find(|p| p.delivery.task_id == id).unwrap();
            if tried {
                hub.begin_handoff_attempt(mine, now).unwrap();
            }
            let revision = hub.view().0.tasks[&format!("p/{id}")]
                .board_revision
                .unwrap();
            match act {
                "take back" => person_takes_back(&hub, &id),
                "finish" => {
                    let finish = v1::BoardTaskFinish {
                        task_id: id.clone(),
                        target: v1::TaskFinishTarget::Done as i32,
                        claim_revision: revision,
                        ..Default::default()
                    };
                    let edit = v1::BoardEdit {
                        project_id: "p".into(),
                        edit: Some(v1::board_edit::Edit::Finish(finish)),
                    };
                    hub.board_edit("owner", edit, now).unwrap();
                }
                _ => {
                    let at = std::time::Instant::now();
                    let reference = if act == "give" {
                        let reference = hub
                            .dispatch_refs
                            .issue("owner", "p", &id, "giver", "a", at)
                            .unwrap();
                        hub.dispatch_refs.set_replacement(&reference, revision);
                        reference
                    } else {
                        // The receiver read the card on the board and noted where it stands; its message is still kept.
                        let checkpoint = v1::BoardCall {
                            from_agent: "a".into(),
                            project_id: "p".into(),
                            tool: "task_checkpoint".into(),
                            arguments_json: serde_json::json!({
                                "task_id": id, "summary": "half done",
                                "commits": ["1111111111111111111111111111111111111111"],
                            })
                            .to_string(),
                            from_run_id: vec![2; 16],
                            ..Default::default()
                        };
                        board_result(hub.board_call("receiver", &checkpoint, now));
                        let bound = crate::dispatch_ref::Transfer {
                            id: [7; 16],
                            first_run: [1; 16],
                            run: [1; 16],
                            leader: None,
                        };
                        hub.dispatch_refs
                            .issue_transfer("owner", "p", &id, "giver", "a", revision, bound, at)
                            .unwrap()
                    };
                    let args = serde_json::json!({
                        "task_id": id, "replace_claim_revision": revision.to_string(),
                    });
                    let call = v1::BoardCall {
                        from_agent: "a".into(),
                        project_id: "p".into(),
                        tool: "task_claim".into(),
                        arguments_json: args.to_string(),
                        from_run_id: vec![1; 16],
                        dispatch_ref: reference,
                        ..Default::default()
                    };
                    board_result(hub.board_call("giver", &call, now));
                }
            }
            let line = |hub: &Hub| hub.view().0.handoff_deliveries[&mine.id()].1.clone();
            let left: Vec<_> = hub
                .pending_handoffs(now, |_| true, 9)
                .into_iter()
                .map(|p| p.delivery.task_id)
                .collect();
            assert_eq!(left, [other], "{act}, tried={tried}");
            assert!(hub.begin_handoff_attempt(mine, now).is_err());
            assert_eq!(hub.store().setting(&mine.key()).unwrap().is_some(), tried);
            if tried {
                assert_eq!(line(&hub).state(), State::Unresolved);
                hub.settle_handoff(mine, &crate::handoff::Attempt::Delivered, now)
                    .unwrap();
                assert_eq!(line(&hub).state(), State::Delivered);
            } else {
                assert_eq!(line(&hub).state(), State::Failed);
                assert_eq!(line(&hub).error_code, "task.not_owner");
            }
            let said = line(&hub);
            assert_ne!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
            drop(links);
            drop(hub);
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            assert_eq!(line(&hub), said, "a start of the hub changes nothing");
            hub.expire_handoffs(mine.delivery.valid_until_ms, |_| false)
                .unwrap();
            assert_eq!(line(&hub), said, "nor does the end of the window");
            drop(hub);
            let _ = std::fs::remove_file(&path);
        }
    }

    /// The card went from one agent to the other and back, and neither message was sent yet: both end with the take-back, also when the
    /// hub stops before it could remove the second record.
    #[test]
    fn two_kept_hand_overs_of_a_card_both_end_with_its_take_back() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let (hub, path) = hub_on_file("kept-twice");
        let (id, links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        board_result(transfer(&hub, &id));
        board_result(call_task_board(
            &hub,
            "receiver",
            "handoff",
            serde_json::json!({"to": "giver/a", "task_id": id, "summary": "yours after all"}),
        ));
        let now = crate::server::now_ms();
        let kept = hub.pending_handoffs(now, |_| true, 9);
        assert_eq!(kept.len(), 2);
        let last = kept.iter().map(|p| p.key()).max().unwrap();
        // The second removal fails, as one that a stop of the hub cut off.
        let sql = |hub: &Hub, sql: &str| hub.store().lock().unwrap().execute_batch(sql).unwrap();
        sql(
            &hub,
            &format!(
                "CREATE TRIGGER cut BEFORE DELETE ON settings WHEN OLD.key = '{last}' BEGIN SELECT RAISE(ABORT, 'disk'); END;"
            ),
        );
        person_takes_back(&hub, &id);
        assert!(hub.pending_handoffs(now, |_| true, 9).is_empty());
        assert!(hub.store().setting(&last).unwrap().is_some());
        sql(&hub, "DROP TRIGGER cut;");
        drop(links);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(hub.pending_handoffs(now, |_| true, 9).is_empty());
        for pending in &kept {
            assert!(hub.begin_handoff_attempt(pending, now).is_err());
        }
        hub.expire_handoffs(now, |_| false).unwrap();
        assert!(hub.store().setting(&last).unwrap().is_none());
        for pending in &kept {
            assert_eq!(
                hub.view().0.handoff_deliveries[&pending.id()].1.state(),
                v1::TaskHandoffDeliveryState::Failed
            );
        }
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn acknowledging_expiry_during_reattachment_leaves_the_claim_in_place() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (id, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        board_result(transfer(&hub, &id));
        let pending = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        restart_receiver(&hub, &[2]);
        let now = pending.delivery.valid_until_ms;
        hub.expire_handoffs(now, |_| false).unwrap();
        hub.acknowledge_task_handoff(&pending.id(), now).unwrap();
        assert!(hub.store().setting(&pending.key()).unwrap().is_some());
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
        restart_receiver_agent(&hub, 2);
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_complete",
            serde_json::json!({"task_id": id, "summary": "done"}),
        ));
        hub.expire_handoffs(now, |_| false).unwrap();
        assert!(hub.store().setting(&pending.key()).unwrap().is_none());
        assert!(hub.view().0.tasks[&format!("p/{id}")].done);
    }

    #[tokio::test]
    async fn durable_handoff_recovers_after_commit_before_send_and_reuses_the_lost_receipt_id() {
        use crate::{handoff, router::ToNode};
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::{self, command_ok, command_request, command_response};

        let (hub, path) = hub_on_file("handoff-pre-send");
        let (task, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let (_receiver, mut unsent) = hub
            .router()
            .register_with_capabilities("receiver", vec![TASK_HANDOFF_V1.into()]);
        let answer = transfer(&hub, &task);
        assert!(
            answer.handoff.is_none(),
            "legacy send must not race the durable queue"
        );
        board_result(answer);
        assert!(unsent.try_recv().is_err());
        let before = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        assert_eq!(hub.view().0.tasks[&format!("p/{task}")].owner, "receiver/a");
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let (_receiver, mut commands, _) = hub
            .node_link_opened("receiver", vec![TASK_HANDOFF_V1.into()], 20)
            .unwrap();
        let pending = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        assert_eq!(pending, before);
        assert!(!hub
            .begin_handoff_attempt(&pending, crate::server::now_ms())
            .unwrap());
        let router = hub.router();
        let receive = |command| {
            let ToNode::Command { request, reply, .. } = command else {
                panic!("unexpected command");
            };
            let Some(command_request::Command::DeliverTaskHandoff(delivery)) = request.command
            else {
                panic!("expected a durable delivery");
            };
            (delivery, reply)
        };
        let (result, accepted) = tokio::join!(handoff::send_on(router, &pending), async {
            let (delivery, reply) = receive(commands.recv().await.unwrap());
            drop(reply); // The receiver accepted it, but the return path broke.
            delivery
        });
        assert_eq!(result, handoff::Attempt::Retry);
        assert_eq!(accepted, pending.delivery);
        assert!(hub.handoff_is_pending(&accepted.delivery_id, crate::server::now_ms()));

        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let (_receiver, mut commands, _) = hub
            .node_link_opened("receiver", vec![TASK_HANDOFF_V1.into()], 30)
            .unwrap();
        let pending = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        assert!(hub
            .begin_handoff_attempt(&pending, crate::server::now_ms())
            .unwrap());
        let router = hub.router();

        let (result, ()) = tokio::join!(handoff::send_on(router, &pending), async {
            let (delivery, reply) = receive(commands.recv().await.unwrap());
            assert_eq!(
                delivery, accepted,
                "receiver deduplicates the identical delivery"
            );
            reply
                .send(v1::CommandResponse {
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::TaskHandoffReceipt(
                            v1::TaskHandoffReceipt {
                                delivery_id: accepted.delivery_id.clone(),
                                receiver_run_id: accepted.receiver_run_id.clone(),
                            },
                        )),
                    })),
                    ..Default::default()
                })
                .unwrap();
        });
        assert_eq!(result, handoff::Attempt::Delivered);
        hub.settle_handoff(&pending, &result, crate::server::now_ms())
            .unwrap();
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let (view, pos) = hub.view();
        let snapshot = crate::server::snapshot_of(&view, pos);
        assert_eq!(snapshot.task_handoff_deliveries.len(), 1);
        assert_eq!(
            snapshot.task_handoff_deliveries[0].state(),
            DeliveryState::Delivered
        );
        assert!(hub.store().handoff_settings().unwrap().is_empty());
        assert_eq!(hub.view().0.tasks[&format!("p/{task}")].owner, "receiver/a");
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn an_expired_handoff_is_visible_and_acknowledgment_frees_its_reservation_after_restart() {
        let (hub, path) = hub_on_file("handoff-status");
        let (task, _links) = stage_handoff(
            &hub,
            vec![agora_protocol::handshake::TASK_HANDOFF_V1.into()],
        );
        board_result(transfer(&hub, &task));
        let (view, pos) = hub.view();
        let owner = crate::server::snapshot_of(&view, pos);
        let queued = &owner.task_handoff_deliveries[0];
        assert_eq!(queued.state(), DeliveryState::Pending);
        assert!(hub
            .acknowledge_task_handoff(&queued.delivery_id, queued.changed_at_ms)
            .is_err());
        let deadline = queued.changed_at_ms + crate::handoff::WINDOW_MS;
        let pending = hub
            .pending_handoffs(deadline - 1, |_| true, 1)
            .pop()
            .unwrap();
        hub.expire_handoffs(deadline, |_| false).unwrap();
        assert!(hub.pending_handoffs(deadline - 1, |_| true, 1).is_empty());
        assert!(hub.begin_handoff_attempt(&pending, deadline - 1).is_err());
        let (view, pos) = hub.view();
        let snapshot = crate::server::snapshot_of(&view, pos);
        let outcome = &snapshot.task_handoff_deliveries[0];
        assert_eq!(outcome.state(), DeliveryState::Unresolved);
        assert!(!outcome.acknowledged);
        assert_eq!(view.tasks[&format!("p/{task}")].owner, "receiver/a");
        assert_eq!(hub.store().handoff_settings().unwrap().len(), 1);
        let member =
            crate::scope::Scope::from_view(["giver/p".into(), "receiver/p".into()].into(), &view);
        assert!(crate::server::snapshot_of(&member.filter_view(&view), pos)
            .task_handoff_deliveries
            .is_empty());
        drop(hub);

        let hub = Hub::open_at(SqliteStore::open(&path).unwrap(), deadline + 1).unwrap();
        let before = hub.view().1;
        hub.acknowledge_task_handoff(&outcome.delivery_id, deadline + 2)
            .unwrap();
        hub.acknowledge_task_handoff(&outcome.delivery_id, deadline + 2)
            .unwrap();
        let (view, pos) = hub.view();
        assert_eq!(pos, before + 1, "a repeat does not record a second event");
        assert_eq!(view.tasks[&format!("p/{task}")].owner, "receiver/a");
        assert!(hub.store().handoff_settings().unwrap().is_empty());
        drop(hub);

        let hub = Hub::open_at(SqliteStore::open(&path).unwrap(), deadline + 3).unwrap();
        let (view, pos) = hub.view();
        let snapshot = crate::server::snapshot_of(&view, pos);
        let outcome = &snapshot.task_handoff_deliveries[0];
        assert_eq!(outcome.state(), DeliveryState::Unresolved);
        assert!(outcome.acknowledged);
        assert_eq!(view.tasks[&format!("p/{task}")].owner, "receiver/a");
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn a_task_handoff_queue_write_failure_preserves_the_giver() {
        let (hub, path) = hub_on_file("handoff-store-refusal");
        let caps = vec![agora_protocol::handshake::TASK_HANDOFF_V1.into()];
        let (task, _links) = stage_handoff(&hub, caps);
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TRIGGER no_handoff BEFORE INSERT ON settings
             WHEN NEW.key GLOB 'task-handoff.*'
             BEGIN SELECT RAISE(ABORT, 'full'); END;",
        )
        .unwrap();
        let answer = transfer(&hub, &task);
        assert!(matches!(answer.verdict, crate::board::Verdict::Invalid(_)));
        assert_eq!(hub.view().0.tasks[&format!("p/{task}")].owner, "giver/a");
        assert!(hub.store().handoff_settings().unwrap().is_empty());
        db.execute_batch("DROP TRIGGER no_handoff;").unwrap();
        board_result(transfer(&hub, &task));
        drop(db);
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn rejection_compensates_only_the_revision_created_by_the_handoff() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (task, _links) = stage_handoff(
            &hub,
            vec![agora_protocol::handshake::TASK_HANDOFF_V1.into()],
        );
        let now = crate::server::now_ms();
        let pending = || hub.pending_handoffs(now, |_| true, 1).pop().unwrap();
        board_result(transfer(&hub, &task));
        hub.settle_handoff(
            &pending(),
            &crate::handoff::Attempt::Rejected(agora_protocol::ErrorCode::MeshRecipientUnknown),
            now,
        )
        .unwrap();
        let key = format!("p/{task}");
        assert_eq!(hub.view().0.tasks[&key].owner, "giver/a");

        board_result(transfer(&hub, &task));
        let rejected = pending();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_complete",
            serde_json::json!({"task_id": task, "summary": "finished"}),
        ));
        hub.settle_handoff(
            &rejected,
            &crate::handoff::Attempt::Rejected(agora_protocol::ErrorCode::MeshRecipientUnknown),
            now,
        )
        .unwrap();
        assert!(hub.view().0.tasks[&key].done);
        assert_eq!(hub.view().0.tasks[&key].owner, "receiver/a");
    }

    /// #957: a machine that connects while another process writes the hub's database is shown online. The record of its connection
    /// read before it wrote, in a deferred transaction, so SQLite answered "database is locked" at once instead of waiting; the
    /// failure was dropped, and the machine stayed connected but offline in every view, with nothing to correct it (seen as "the node
    /// never came back online": the test's own `agora hub login` wrote the database while the node reconnected).
    #[test]
    fn a_machine_that_connects_while_another_process_writes_is_shown_online() {
        let (hub, path) = hub_on_file("presence-busy");
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("BEGIN IMMEDIATE; INSERT OR REPLACE INTO settings (key, value) VALUES ('other', x'00');")
            .unwrap();
        let commit = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            other.execute_batch("COMMIT;").unwrap();
        });
        let opened = hub.node_link_opened("n1", Vec::new(), 1);
        commit.join().unwrap();
        assert!(opened.is_ok());
        assert!(hub.view().0.nodes.get("n1").is_some_and(|n| n.online));
        drop(hub);
        remove_db(&path);
    }

    /// #957: a connection whose opening the hub cannot record is not live: the error comes back (the server ends the connection),
    /// the router does not have the node, and the node's next connection, once the store works again, is recorded online. Before,
    /// the router took it and the failure was dropped, so the machine was connected but shown offline for as long as it stayed.
    #[test]
    fn a_connection_whose_opening_cannot_be_recorded_is_not_kept() {
        let (hub, path) = hub_on_file("presence-refused");
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        assert!(hub.node_link_opened("n1", Vec::new(), 1).is_err());
        assert!(!hub.router().is_connected("n1"));
        assert!(!hub.view().0.nodes.get("n1").is_some_and(|n| n.online));
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let (_reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 2).unwrap();
        assert_eq!(generation, 1);
        assert!(hub.router().is_connected("n1"));
        assert!(hub.view().0.nodes["n1"].online);
        drop(hub);
        remove_db(&path);
    }

    const REFUSE_EVENTS: &str =
        "CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;";

    /// The presence facts in the log about `node`, as `(up, reason, generation)` (`NodeOffline` is `(false, -1, 0)`).
    fn presence(hub: &Hub, node: &str) -> Vec<(bool, i32, u64)> {
        hub.store()
            .events_after(0, 10_000)
            .unwrap()
            .iter()
            .filter_map(decode)
            .filter_map(|d| match &d.event.body {
                Some(Body::NodeLink(l)) if l.node_id == node => {
                    Some((l.up, l.reason, l.generation))
                }
                Some(Body::NodeOffline(o)) if o.node_id == node => Some((false, -1, 0)),
                _ => None,
            })
            .collect()
    }

    /// #996: the end of a connection the store refused to record is kept, not dropped, and written once the store works again,
    /// with no reconnect: the view, a live subscriber and a rebuilt view all show the machine offline, and it can be forgotten.
    /// Before, the failure was dropped and the machine that had left stayed online until it came back or the hub restarted.
    #[test]
    fn a_connection_whose_end_cannot_be_recorded_is_recorded_once_the_store_works() {
        let (hub, path) = hub_on_file("presence-end-refused");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let sub = hub.subscribe(None).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        assert!(!hub.router().is_connected("n1"));
        assert!(hub.has_unrecorded());
        assert!(hub.record_unrecorded().is_err());
        assert!(hub.has_unrecorded());
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        hub.record_unrecorded().unwrap();
        assert!(!hub.has_unrecorded());
        let (view, _) = hub.view();
        assert!(!view.nodes["n1"].online);
        assert_eq!(view.nodes["n1"].last_event_ms, 5);
        assert!(!View::rebuild(hub.store()).unwrap().0.nodes["n1"].online);
        let live: Vec<_> = std::iter::from_fn(|| sub.live.try_recv().ok())
            .filter_map(|d| match &d.event.body {
                Some(Body::NodeLink(l)) => Some((l.up, l.reason, l.generation)),
                Some(Body::NodeOffline(_)) => Some((false, -1, 0)),
                _ => None,
            })
            .collect();
        assert_eq!(
            live,
            [(false, -1, 0), (false, NodeLinkReason::Closed as i32, 1)]
        );
        hub.forget_node("n1", false, 7).unwrap();
        drop(hub);
        remove_db(&path);
    }

    /// #996: when only the second of a connection's two end facts is refused, only that one is kept: the first is not written twice.
    #[test]
    fn only_the_end_facts_the_store_refused_are_written_later() {
        let (hub, path) = hub_on_file("presence-end-partial");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        // The log holds the opening (its `NodeLink` and its published capabilities, ADR-0132); `NodeOffline` is the third event and goes
        // in, `NodeLink` would be the fourth.
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events WHEN (SELECT COUNT(*) FROM events) >= 3 BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        assert!(!hub.view().0.nodes["n1"].online);
        assert!(hub.has_unrecorded());
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        hub.record_unrecorded().unwrap();
        assert_eq!(
            presence(&hub, "n1"),
            [
                (true, NodeLinkReason::Opened as i32, 1),
                (false, -1, 0),
                (false, NodeLinkReason::Closed as i32, 1),
            ]
        );
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0112 Amendment A (review of #1205): a link whose opening the store refuses does not keep the earlier link's agreement on
    /// the hub-wide view; the machine is left out until a link is recorded.
    #[test]
    fn a_refused_link_does_not_keep_the_earlier_agreement_on_the_fleet_view() {
        let (hub, path) = hub_on_file("fleet-refused-link");
        let fleet = vec![agora_protocol::handshake::FLEET_STATUS_V1.to_string()];
        let _first = hub.node_link_opened("n1", fleet.clone(), 1).unwrap();
        assert!(hub.lock().fleet_agreed.contains("n1"));
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_opened("n1", fleet.clone(), 2).is_err());
        assert!(!hub.lock().fleet_agreed.contains("n1"));
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let _again = hub.node_link_opened("n1", fleet, 3).unwrap();
        assert!(hub.lock().fleet_agreed.contains("n1"));
        drop(hub);
        remove_db(&path);
    }

    /// #996: a board call writes the ends the store refused before it decides anything, so the board sees a machine that left as
    /// offline (never hands work to it) and its events come after that record. While the store still refuses, the call is answered
    /// `internal` (`board.store`) and the end stays waiting.
    #[test]
    fn a_board_call_records_a_waiting_end_first() {
        let (hub, path) = hub_on_file("presence-end-board");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        let call = agora_protocol::v1::BoardCall {
            from_agent: "a".into(),
            project_id: "p".into(),
            tool: "task_list".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        match hub.board_call("n2", &call, 7).verdict {
            crate::board::Verdict::Invalid(e) => assert_eq!(
                e,
                agora_protocol::Error::new(agora_protocol::ErrorCode::Internal)
                    .with("incident_id", "board.store")
            ),
            _ => panic!("a board call went ahead while a machine's end could not be recorded"),
        }
        assert!(hub.has_unrecorded());
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let _ = hub.board_call("n2", &call, 8);
        assert!(!hub.has_unrecorded());
        assert!(!hub.view().0.nodes["n1"].online);
        drop(hub);
        remove_db(&path);
    }

    /// #996: a waiting end the store does not apply (the hub's count of its own facts no longer matches the store's) is not
    /// dropped: the attempt fails, the count is read again, and the next attempt writes it.
    #[test]
    fn a_waiting_end_the_store_does_not_apply_is_kept_and_written_later() {
        let (hub, path) = hub_on_file("presence-end-unapplied");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        other
            .execute_batch("DROP TRIGGER no_events; UPDATE producers SET last_seq = last_seq + 1 WHERE producer = 'hub';")
            .unwrap();
        assert!(hub.record_unrecorded().is_err());
        assert!(hub.has_unrecorded());
        assert!(hub.view().0.nodes["n1"].online);
        hub.record_unrecorded().unwrap();
        assert!(!hub.has_unrecorded());
        assert!(!hub.view().0.nodes["n1"].online);
        assert!(!View::rebuild(hub.store()).unwrap().0.nodes["n1"].online);
        drop(hub);
        remove_db(&path);
    }

    /// #996: a machine that dials again after its last end could not be recorded is recorded down, then up, in that order, so the
    /// late end never hides the new connection. While the store still refuses, the new connection is not kept (#957); once it
    /// works, the next one is recorded online, with the next generation.
    #[test]
    fn a_machine_whose_end_was_not_recorded_comes_back_online_in_order() {
        let (hub, path) = hub_on_file("presence-end-then-open");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_closed(reg, generation, true, 5, 6));
        assert!(hub.node_link_opened("n1", Vec::new(), 7).is_err());
        assert!(!hub.router().is_connected("n1"));
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let (_reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 8).unwrap();
        assert_eq!(generation, 2);
        assert!(!hub.has_unrecorded());
        assert!(hub.router().is_connected("n1"));
        assert!(hub.view().0.nodes["n1"].online);
        assert!(View::rebuild(hub.store()).unwrap().0.nodes["n1"].online);
        assert_eq!(
            presence(&hub, "n1"),
            [
                (true, NodeLinkReason::Opened as i32, 1),
                (false, -1, 0),
                (false, NodeLinkReason::Silent as i32, 1),
                (true, NodeLinkReason::Opened as i32, 2),
            ]
        );
        drop(hub);
        remove_db(&path);
    }

    /// How a machine's end reaches the log in [`rejoin_asks`].
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum End {
        /// Recorded when the connection ends, and looked at (as `server.rs` does) before the machine dials again.
        Recorded,
        /// Refused when the connection ends; the machine's redial writes it, then its own `up`, in one step.
        Owed,
        /// Refused when the connection ends; a first redial writes it but not its own `up`, and a second redial writes the `up`.
        OwedSplit,
    }

    /// `(node, project)` pairs board membership asks to hand over their local work.
    type Asks = Vec<(String, String)>;

    /// #1036: what board membership asks when `n1` leaves the project `p` it shares with the other `nodes` and dials again (each
    /// node runs an agent in `p`), and what the look after that asks.
    fn rejoin_asks(name: &str, nodes: &[&str], end: End) -> (Asks, Asks) {
        let (hub, path) = hub_on_file(name);
        let sup = support();
        let mut links = Vec::new();
        for n in nodes {
            let mut s = open_session(&hub, &sup, n);
            links.push(hub.node_link_opened(n, Vec::new(), 1).unwrap());
            hub.ingest(&mut s, &online(n, 1)).unwrap();
            hub.ingest(&mut s, &agent(n, 2, "a")).unwrap();
        }
        // The project became shared: every node was asked, and every one answered.
        assert_eq!(hub.board_membership(3).len(), nodes.len());
        assert!(hub.board_membership(3).is_empty());
        for n in nodes {
            hub.board_join_settled(n, "p");
        }
        let other = rusqlite::Connection::open(&path).unwrap();
        if end != End::Recorded {
            other.execute_batch(REFUSE_EVENTS).unwrap();
        }
        let (reg, _cmds, generation) = links.remove(0);
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        // What the server does right after a connection's end.
        assert!(hub.board_membership(6).is_empty());
        if end == End::OwedSplit {
            let held: i64 = other
                .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
                .unwrap();
            other
                .execute_batch(&format!(
                    "DROP TRIGGER no_events; CREATE TRIGGER no_events BEFORE INSERT ON events WHEN (SELECT COUNT(*) FROM events) >= {} BEGIN SELECT RAISE(ABORT, 'full'); END;",
                    held + 2
                ))
                .unwrap();
            assert!(hub.node_link_opened("n1", Vec::new(), 7).is_err());
            assert!(!hub.has_unrecorded());
            assert!(!hub.view().0.nodes["n1"].online);
        }
        if end != End::Recorded {
            other.execute_batch("DROP TRIGGER no_events;").unwrap();
        }
        let _back = hub.node_link_opened("n1", Vec::new(), 8).unwrap();
        assert!(!hub.has_unrecorded());
        assert!(hub.view().0.nodes["n1"].online);
        let mut asked = hub.board_membership(8);
        asked.sort();
        let again = hub.board_membership(9);
        drop(hub);
        remove_db(&path);
        (asked, again)
    }

    /// #1036: a machine whose end the store refused, and whose own redial then writes that end and its new `up` together, is asked
    /// to hand over its local board work (ADR-0039 amendment B) exactly as after an end recorded at once, and only once; so are the
    /// other nodes the same look asks. Before, board membership saw the machine online at both looks and asked nobody.
    #[test]
    fn a_machine_whose_end_is_written_by_its_own_redial_is_asked_to_rejoin_the_board() {
        let pairs = |nodes: &[&str]| -> Asks {
            nodes
                .iter()
                .map(|n| ((*n).to_string(), "p".to_string()))
                .collect()
        };
        // Three nodes: the project stays shared while n1 is away, so n1 alone is asked when it is back. Two nodes: it stops being
        // shared, so both are asked.
        for (nodes, expected) in [
            (&["n1", "n2", "n3"][..], pairs(&["n1"])),
            (&["n1", "n2"][..], pairs(&["n1", "n2"])),
        ] {
            for end in [End::Recorded, End::Owed, End::OwedSplit] {
                let name = format!("board-rejoin-{}-{end:?}", nodes.len());
                assert_eq!(
                    rejoin_asks(&name, nodes, end),
                    (expected.clone(), Vec::new()),
                    "{nodes:?} {end:?}"
                );
            }
        }
    }

    /// ADR-0112: `fleet_status` is answered on a solo hub, refused `board.not_allowed` (no parameters) once the hub has people
    /// besides the owner, and answered again when the owner turns it on; it names no project.
    #[test]
    fn fleet_status_is_answered_alone_and_on_a_team_only_with_the_owners_switch() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        // Amendment A: n1's link agreed on the view; n2's did not (its policy, or an older node), so it is left out.
        let _n1 = hub
            .node_link_opened(
                "n1",
                vec![agora_protocol::handshake::FLEET_STATUS_V1.into()],
                2,
            )
            .unwrap();
        let mut s2 = open_session(&hub, &sup, "n2");
        hub.ingest(&mut s2, &online("n2", 1)).unwrap();
        let _n2 = hub.node_link_opened("n2", Vec::new(), 3).unwrap();
        let call = agora_protocol::v1::BoardCall {
            from_agent: "a".into(),
            tool: "fleet_status".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        let answered = |hub: &Hub| match hub.board_call("n1", &call, 5).verdict {
            crate::board::Verdict::Done { result, is_error } => {
                let text: serde_json::Value =
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
                (text, is_error)
            }
            other => panic!("{other:?}"),
        };
        let (text, is_error) = answered(&hub);
        assert!(!is_error, "{text}");
        assert_eq!(text["machines"][0]["id"], "n1", "{text}");
        assert_eq!(text["machines"].as_array().unwrap().len(), 1, "{text}");
        assert_eq!(text["partial"], false);
        // Once n2 connects again and agrees, it is listed; a later link that does not agree takes it out again.
        let _n2 = hub
            .node_link_opened(
                "n2",
                vec![agora_protocol::handshake::FLEET_STATUS_V1.into()],
                4,
            )
            .unwrap();
        assert_eq!(answered(&hub).0["machines"].as_array().unwrap().len(), 2);
        let _n2 = hub.node_link_opened("n2", Vec::new(), 5).unwrap();
        assert_eq!(answered(&hub).0["machines"].as_array().unwrap().len(), 1);
        // A node whose link did not agree is not answered at all (it answers its agents from itself).
        match hub.board_call("n2", &call, 6).verdict {
            crate::board::Verdict::Done { result, is_error } => {
                assert!(is_error);
                let text: serde_json::Value =
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
                assert_eq!(
                    text,
                    serde_json::json!({"error": {"code": "protocol.capability_missing", "params": {"capability": "mesh.fleet_status.v1"}}})
                );
            }
            other => panic!("{other:?}"),
        }

        crate::users::Users::new(hub.store())
            .add("Eda", crate::users::Role::Member, 2)
            .unwrap();
        let (text, is_error) = answered(&hub);
        assert!(is_error);
        assert_eq!(
            text,
            serde_json::json!({"error": {"code": "board.not_allowed", "params": {}}})
        );

        crate::users::set_fleet_switch(hub.store(), true, 3).unwrap();
        let (text, is_error) = answered(&hub);
        assert!(!is_error, "{text}");
        assert_eq!(text["machines"][0]["id"], "n1");
        crate::users::set_fleet_switch(hub.store(), false, 4).unwrap();
        assert!(answered(&hub).1);

        // It names no project and takes an object.
        for (project, args, field) in [("p", "{}", "project_id"), ("", "[]", "arguments_json")] {
            let bad = agora_protocol::v1::BoardCall {
                project_id: project.into(),
                arguments_json: args.into(),
                ..call.clone()
            };
            match hub.board_call("n1", &bad, 6).verdict {
                crate::board::Verdict::Invalid(e) => {
                    assert_eq!(e.code, agora_protocol::ErrorCode::ProtocolInvalidMessage);
                    assert_eq!(
                        e.params.get("field"),
                        Some(&agora_protocol::ParamValue::Str(field.into()))
                    );
                }
                other => panic!("{other:?}"),
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod local_node_tests {
    use super::*;

    /// ADR-0019 Amendment A decision 9: the certificate file of the hub's own home counts only when it is exactly one certificate.
    #[test]
    fn only_a_file_of_exactly_one_certificate_has_a_serial() {
        let ca = crate::ca::Ca::generate("hub ca").unwrap();
        let (_, csr) = crate::ca::new_device_request().unwrap();
        let issued = ca.issue_node("laptop", &csr).unwrap();
        let pem = issued.cert_pem.clone();
        assert_eq!(
            one_certificate_serial(pem.as_bytes()),
            Some(issued.serial_hex.clone())
        );
        assert_eq!(
            one_certificate_serial(pem.replace('\n', "\r\n").as_bytes()),
            Some(issued.serial_hex.clone())
        );
        assert_eq!(
            one_certificate_serial(format!("\n  {pem}\n\n").as_bytes()),
            Some(issued.serial_hex)
        );
        // A chain, half of it, a key, garbled text or not text: none.
        let stray_end = pem.replacen(
            "-----END CERTIFICATE-----",
            "-----END CERTIFICATE-----\njunk\n-----END CERTIFICATE-----",
            1,
        );
        assert_eq!(one_certificate_serial(stray_end.as_bytes()), None);
        assert_eq!(
            one_certificate_serial(format!("{pem}{pem}").as_bytes()),
            None
        );
        assert_eq!(
            one_certificate_serial(format!("{pem}{}", ca.cert_pem()).as_bytes()),
            None
        );
        assert_eq!(
            one_certificate_serial(b"-----BEGIN CERTIFICATE-----\nAAAA\n"),
            None
        );
        assert_eq!(
            one_certificate_serial(
                b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n"
            ),
            None
        );
        assert_eq!(
            one_certificate_serial(
                b"-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n"
            ),
            None
        );
        assert_eq!(one_certificate_serial(&[0xff, 0xfe]), None);
    }

    /// F2800: a failed read of the step-down record is retried, not remembered as "no record" for the life of the process (a hub that
    /// had stepped down for the owner's record would otherwise serve again).
    #[test]
    fn a_failed_read_of_the_step_down_record_is_read_again() {
        use prost::Message;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        // Control: nothing stored is no record, and that answer is kept.
        assert!(hub.superseded().is_none());
        assert!(!hub.superseded_for_window());
        let store = SqliteStore::open_in_memory().unwrap();
        // Inject the failure before open: a BLOB read of this integer fails, without breaking the hub's other startup reads.
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, 1)",
                [crate::hub_record::SUPERSEDED_KEY],
            )
            .unwrap();
        assert!(store.setting(crate::hub_record::SUPERSEDED_KEY).is_err());
        let hub = Hub::open(store).unwrap();
        assert!(hub.superseded().is_none(), "the read fails: no answer yet");
        assert!(
            !hub.superseded_for_window(),
            "retain the existing read-error verdict"
        );
        let record = agora_protocol::v1::HubRecord {
            epoch: 5,
            ..Default::default()
        };
        hub.store()
            .set_setting(crate::hub_record::SUPERSEDED_KEY, &record.encode_to_vec())
            .unwrap();
        assert!(
            hub.superseded_for_window(),
            "a failed startup read must be retried"
        );
        assert_eq!(hub.superseded().map(|r| r.epoch), Some(5));
    }
}
