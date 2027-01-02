use super::*;

#[cfg(test)]
#[path = "../../../agora-mesh/support/card_walk.rs"]
mod card_walk;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod board_tests {
    use super::*;
    use crate::projection::{AgentView, NodeView};
    use agora_protocol::v1::AgentState;

    /// t-18384: no card a person, an agent or a flow can bring about is one this hub does not read back: one such card would take the
    /// whole board away at the hub's next start (t-6485, t-18383).
    #[test]
    fn every_card_the_board_can_come_to_is_read_back() {
        for (flow, steps, least) in [(false, usize::MAX, 50), (true, 6, 200)] {
            let walk = card_walk::Walk {
                agents: ["n1/a", "n2/b"],
                flow,
                steps,
                settle: |_| {},
            };
            let mut lost = Vec::new();
            let states = walk.each(|way, mesh| {
                let stored = Boards::new();
                let of = |b: &Boards| {
                    b.by_project
                        .lock()
                        .unwrap()
                        .get("p")
                        .map(Mesh::export_tasks)
                };
                stored
                    .by_project
                    .lock()
                    .unwrap()
                    .insert("p".into(), mesh.clone());
                let record = stored.snapshot("p", 10).unwrap();
                // t-19270: and it is stored in the very bytes it always was.
                assert!(
                    record == stored.snapshot_whole("p", 10, 0, None).unwrap(),
                    "{way:?}"
                );
                let again = Boards::new();
                again.load("p", &record, 10);
                if of(&again) != of(&stored) {
                    lost.push((way.to_vec(), of(&stored), of(&again)));
                }
            });
            assert!(
                lost.is_empty(),
                "{} of {states} states are not read back as they were; the first: {:#?}",
                lost.len(),
                lost[0]
            );
            println!("flow {flow}: {states} states");
            assert!(states > least, "the walk went nowhere: {states}");
        }
    }

    /// t-3451 (agora-ac's F1): every shared board stores its lease ids, so two spellings of a project that each counted their own
    /// may both hold a live `l-1`. The merge keeps the first one's id, gives the other a new one above every id (one per grant, so a
    /// grant's paths stay one grant), and the merged board loads and keeps both ids.
    #[test]
    fn merging_boards_that_each_hold_a_live_l1_gives_the_later_one_a_new_id() {
        let board = |holder: &str, paths: &[&str]| {
            let leases: Vec<Value> = paths
                .iter()
                .map(|p| json!({"path": p, "holder": holder, "expires_at_ms": 10_000, "lease_id": "l-1"}))
                .collect();
            json!({"next": 3, "tasks": [], "leases": leases})
                .to_string()
                .into_bytes()
        };
        let b = Boards::default();
        let m = b.merge_snapshots(
            &[board("n1/a", &["a.rs"]), board("n2/b", &["b.rs", "c.rs"])],
            100,
            |_| true,
        );
        let v: Value = serde_json::from_slice(&m.bytes).unwrap();
        let id_of = |path: &str| {
            v["leases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|l| l["path"] == path)
                .map(|l| l["lease_id"].as_str().unwrap().to_string())
                .unwrap()
        };
        assert_eq!(id_of("a.rs"), "l-1");
        assert_eq!(id_of("b.rs"), "l-3");
        assert_eq!(id_of("c.rs"), "l-3", "one grant stays one grant");
        assert_eq!(v["next"], 4);
        b.load("p", &m.bytes, 100);
        assert!(b.has("p"), "the merged board is not refused");
        let stored: Value = serde_json::from_slice(&b.snapshot("p", 200).unwrap()).unwrap();
        let ids: BTreeSet<&str> = stored["leases"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l["lease_id"].as_str())
            .collect();
        assert_eq!(ids, BTreeSet::from(["l-1", "l-3"]));
    }

    #[test]
    fn merging_a_board_remaps_parent_links_without_restating_unaffected_tasks() {
        let board = |tasks: Value| {
            json!({"next": 10, "tasks": tasks, "leases": []})
                .to_string()
                .into_bytes()
        };
        let task = |id: &str, title: &str, parent: Option<&str>| {
            json!({
                "id": id, "title": title, "detail": "", "depends_on": [], "done": false,
                "owner": null, "summary": "", "parent_task_id": parent
            })
        };
        let first = board(json!([
            task("t-1", "first", None),
            task("t-3", "unaffected parent", None),
            task("t-4", "unaffected child", Some("t-3")),
        ]));
        let later = board(json!([
            task("t-1", "second", None),
            task("t-2", "child", Some("t-1")),
        ]));
        let boards = Boards::new();
        let merged = boards.merge_snapshots(&[first, later], 0, |_| true);
        assert_eq!(
            merged.restated,
            BTreeSet::from(["t-1".into(), "t-10".into()])
        );
        boards.load("p", &merged.bytes, 0);
        let events = boards.task_changes("p", &merged.restated);
        assert!(!events.iter().any(
            |b| matches!(b, Body::TaskChanged(e) if e.task_id == "t-3" || e.task_id == "t-4")
        ));
        assert!(events.iter().any(|b| matches!(b, Body::TaskParentLinked(e) if e.task_id == "t-2" && e.parent_task_id == "t-10")));
        let reopened: Value = serde_json::from_slice(&boards.snapshot("p", 0).unwrap()).unwrap();
        let child = reopened["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == "child")
            .unwrap();
        assert_eq!(child["parent_task_id"], "t-10");
    }

    /// #1150 (ADR-0115 note 4): a dependency on a task its own board no longer has stays unmet after a merge. It never names another
    /// board's task with that id, whichever board came first; its new id is one no task has, and new tasks never get it.
    #[test]
    fn a_merged_dependency_never_names_another_boards_task() {
        let board = |next: u64, tasks: Value| {
            json!({"next": next, "tasks": tasks, "leases": []})
                .to_string()
                .into_bytes()
        };
        let task = |id: &str, title: &str, deps: &[&str]| json!({"id": id, "title": title, "detail": "", "depends_on": deps, "done": false, "owner": null, "summary": ""});
        // The later board's `t-3` waits for its own `t-1`, gone; the first board's `t-5` waits for its own `t-2`, gone, which the
        // later board has (and keeps: no earlier board had it).
        let first = board(
            6,
            json!([
                task("t-1", "first one", &[]),
                task("t-5", "first five", &["t-2"])
            ]),
        );
        let later = board(
            4,
            json!([
                task("t-2", "later two", &[]),
                task("t-3", "later three", &["t-1"])
            ]),
        );
        let m = Boards::default().merge_snapshots(&[first, later], 0, |_| true);
        let v: Value = serde_json::from_slice(&m.bytes).unwrap();
        let tasks = v["tasks"].as_array().unwrap();
        let by_title = |t: &str| tasks.iter().find(|x| x["title"] == t).unwrap();
        let ids: BTreeSet<&str> = tasks.iter().map(|t| t["id"].as_str().unwrap()).collect();
        assert_eq!(by_title("later two")["id"], "t-2");
        assert_eq!(by_title("first one")["id"], "t-1");
        let next = v["next"].as_u64().unwrap();
        for (title, gone) in [("later three", "t-1"), ("first five", "t-2")] {
            let dep = by_title(title)["depends_on"][0]
                .as_str()
                .unwrap()
                .to_string();
            assert_ne!(dep, gone, "{title} names another board's task: {v}");
            assert!(!ids.contains(dep.as_str()), "{title} waits for a task: {v}");
            let n: u64 = dep.strip_prefix("t-").unwrap().parse().unwrap();
            assert!(n < next, "a new task could get {dep}: {v}");
        }
        assert!(
            m.notices.is_empty() && m.restated.is_empty(),
            "no id was taken twice"
        );
        // Loaded, both still wait.
        let b = Boards::default();
        b.load("p", &m.bytes, 0);
        let entries = b.by_project.lock().unwrap()["p"].export_tasks().1;
        for title in ["later three", "first five"] {
            let e = entries.iter().find(|e| e.title == title).unwrap();
            assert!(e.depends_on.iter().all(|d| !ids.contains(d.as_str())));
        }
    }

    fn merge_lease(path: &str, holder: &str, expires: u64) -> Value {
        json!({"path": path, "holder": holder, "expires_at_ms": expires})
    }

    fn lease_board(leases: Value) -> Vec<u8> {
        json!({"next": 1, "tasks": [], "leases": leases})
            .to_string()
            .into_bytes()
    }

    /// A merged board's leases as `(path, holder, live)`, and the `(path, holder)` loading it says were released.
    type MergedLeases = (Vec<(String, String, bool)>, Vec<(String, String)>);

    /// The merged board's leases, and what loading it says was released (see [`MergedLeases`]).
    fn merged_leases(b: &Boards, m: &Merged, now: u64) -> MergedLeases {
        let v: Value = serde_json::from_slice(&m.bytes).unwrap();
        let leases = v["leases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                (
                    l["path"].as_str().unwrap().to_string(),
                    l["holder"].as_str().unwrap().to_string(),
                    l["expires_at_ms"].as_u64().unwrap() > now,
                )
            })
            .collect();
        b.load("p", &m.bytes, now);
        let released = b
            .by_project
            .lock()
            .unwrap()
            .get_mut("p")
            .unwrap()
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                Body::LeaseReleased(r) => Some((r.path, r.agent_id)),
                _ => None,
            })
            .collect();
        (leases, released)
    }

    fn told(node: &str, agent: &str, body: Value) -> Notice {
        Notice {
            to_node: node.into(),
            to_agent: agent.into(),
            body: body.to_string(),
        }
    }

    /// #1150 (ADR-0115 note 4, first half): when two boards' live leases hold one path, the first board's holder keeps it and both
    /// are told (`lease_refused`, `lease_conflict`), as after a join; the other lease is passed on as ended, so loading says it was
    /// released. An ended lease never keeps a path from a live one.
    #[test]
    fn a_merged_lease_on_a_held_path_tells_both_holders() {
        let first = lease_board(json!([
            merge_lease("src/a", "n1/x", 500),
            merge_lease("src/b", "n1/x", 50)
        ]));
        let later = lease_board(json!([
            merge_lease("src/a", "n2/y", 500),
            merge_lease("src/b", "n2/y", 500),
            merge_lease("src/a", "n1/x", 500)
        ]));
        let b = Boards::default();
        let m = b.merge_snapshots(&[first, later], 100, |_| true);
        let (leases, released) = merged_leases(&b, &m, 100);
        let live: Vec<(String, String)> = leases
            .iter()
            .filter(|l| l.2)
            .map(|l| (l.0.clone(), l.1.clone()))
            .collect();
        assert_eq!(
            live,
            [
                ("src/a".to_string(), "n1/x".to_string()),
                ("src/b".into(), "n2/y".into())
            ]
        );
        assert_eq!(
            m.notices,
            [
                told(
                    "n2",
                    "y",
                    json!({"board": "lease_refused", "path": "src/a", "holder": "n1/x"})
                ),
                told(
                    "n1",
                    "x",
                    json!({"board": "lease_conflict", "path": "src/a", "other": "n2/y"})
                ),
            ]
        );
        let mut released = released;
        released.sort();
        assert_eq!(
            released,
            [
                ("src/a".to_string(), "n2/y".to_string()),
                ("src/b".into(), "n1/x".into())
            ]
        );
    }

    #[test]
    fn case_lease_merges_same_holder_spellings_without_releasing_the_kept_path() {
        let first = lease_board(json!([merge_lease("Src/Σ.rs", "n1/x", 500)]));
        let next = lease_board(json!([merge_lease("src/ς.rs", "n1/x", 550)]));
        let b = Boards::default();
        let m = b.merge_snapshots(&[first, next], 100, |_| true);
        let (leases, released) = merged_leases(&b, &m, 100);
        assert_eq!(leases, [("Src/Σ.rs".into(), "n1/x".into(), true)]);
        assert!(released.is_empty());
        assert!(m.notices.is_empty());
    }

    #[test]
    fn case_lease_merges_two_holders_and_releases_only_the_loser() {
        let first = lease_board(json!([merge_lease("Src/Σ.rs", "n1/x", 500)]));
        let next = lease_board(json!([merge_lease("src/ς.rs", "n2/y", 550)]));
        let b = Boards::default();
        let m = b.merge_snapshots(&[first, next], 100, |_| true);
        let (leases, released) = merged_leases(&b, &m, 100);
        assert_eq!(
            leases,
            [
                ("Src/Σ.rs".into(), "n1/x".into(), true),
                ("src/ς.rs".into(), "n2/y".into(), false)
            ]
        );
        assert_eq!(released, [("src/ς.rs".into(), "n2/y".into())]);
        assert_eq!(m.notices.len(), 2);
    }

    #[test]
    fn case_lease_load_keeps_the_board_when_legacy_leases_collide() {
        let stored = json!({
            "next": 2,
            "tasks": [{"id": "t-1", "title": "kept", "detail": "", "owner": null, "done": false, "depends_on": []}],
            "leases": [
                merge_lease("Src/Σ.rs", "n1/x", 500),
                merge_lease("src/ς.rs", "n2/y", 550)
            ]
        });
        let b = Boards::default();
        let notices = b.load_retaining(
            "p",
            stored.to_string().as_bytes(),
            100,
            BTreeMap::new(),
            BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(
            notices,
            [
                told(
                    "n2",
                    "y",
                    json!({"board": "lease_refused", "path": "src/ς.rs", "holder": "n1/x"})
                ),
                told(
                    "n1",
                    "x",
                    json!({"board": "lease_conflict", "path": "src/ς.rs", "other": "n2/y"})
                ),
            ]
        );
        let mut boards = b.by_project.lock().unwrap();
        let board = boards
            .get_mut("p")
            .expect("the unrelated task's board is kept");
        assert_eq!(board.export_tasks().1.len(), 1);
        assert_eq!(
            board.export_leases("p", 100),
            [("Src/Σ.rs".into(), AgentId::new("n1/x"), 500)]
        );
        let released = board.take_events();
        assert!(
            matches!(released.as_slice(), [Body::LeaseReleased(e)] if e.agent_id == "n2/y" && e.path == "src/ς.rs")
        );
    }

    /// #1150: different paths that overlap (a folder and a file in it) are one path to a lease. When two boards' live leases hold
    /// such paths for different holders, the rule for one path applies: the running holder keeps its lease, the other one's is passed
    /// on as ended (loading says it was released, so the window stops showing it) and both are told. One holder's own overlapping
    /// leases, and paths that only share a prefix (`lib/a.rs` and `lib/ab.rs`), stay.
    #[test]
    fn a_merged_lease_on_an_overlapping_path_tells_both_holders() {
        let first = lease_board(json!([
            merge_lease("src", "n1/gone", 500),
            merge_lease("lib/a.rs", "n1/x", 500)
        ]));
        let later = lease_board(json!([
            merge_lease("src/a.rs", "n2/y", 500),
            merge_lease("lib", "n2/y", 500),
            merge_lease("lib/ab.rs", "n2/z", 500),
            merge_lease("lib/a.rs/x", "n1/x", 500)
        ]));
        let b = Boards::default();
        let m = b.merge_snapshots(&[first, later], 100, |h| h != "n1/gone");
        let (leases, released) = merged_leases(&b, &m, 100);
        let mut live: Vec<(String, String)> = leases
            .iter()
            .filter(|l| l.2)
            .map(|l| (l.0.clone(), l.1.clone()))
            .collect();
        live.sort();
        assert_eq!(
            live,
            [
                ("lib/a.rs".to_string(), "n1/x".to_string()),
                ("lib/a.rs/x".into(), "n1/x".into()),
                ("lib/ab.rs".into(), "n2/z".into()),
                ("src/a.rs".into(), "n2/y".into()),
            ]
        );
        let mut released = released;
        released.sort();
        assert_eq!(
            released,
            [
                ("lib".to_string(), "n2/y".to_string()),
                ("src".into(), "n1/gone".into())
            ]
        );
        let mut held: Vec<(String, String)> = b.by_project.lock().unwrap()["p"]
            .export_leases("p", 100)
            .into_iter()
            .map(|l| (l.0, l.1.as_str().to_string()))
            .collect();
        held.sort();
        assert_eq!(held, live, "every kept lease is held after loading");
        let mut notices = m.notices.clone();
        notices.sort_by(|a, b| (&a.to_agent, &a.body).cmp(&(&b.to_agent, &b.body)));
        assert_eq!(
            notices,
            [
                told(
                    "n1",
                    "gone",
                    json!({"board": "lease_refused", "path": "src", "holder": "n2/y"})
                ),
                told(
                    "n1",
                    "x",
                    json!({"board": "lease_conflict", "path": "lib", "other": "n2/y"})
                ),
                told(
                    "n2",
                    "y",
                    json!({"board": "lease_conflict", "path": "src", "other": "n1/gone"})
                ),
                told(
                    "n2",
                    "y",
                    json!({"board": "lease_refused", "path": "lib", "holder": "n1/x"})
                ),
            ]
        );
    }

    /// #1150 (review of #1223, H1): an ended lease of any merged board, the folded board's own included, is passed on, so loading says
    /// it was released and a window that rebuilt its view from the log stops showing it held; but not when the holder that keeps
    /// the path is its own (its release would end the kept lease in that view).
    #[test]
    fn a_merge_passes_ended_leases_on_to_be_released() {
        let own = lease_board(json!([
            merge_lease("src/old", "n1/x", 50),
            merge_lease("src/c", "n1/x", 50)
        ]));
        let other = lease_board(json!([merge_lease("src/c", "n1/x", 500)]));
        let b = Boards::default();
        let m = b.merge_snapshots(&[own, other], 100, |_| true);
        let (leases, released) = merged_leases(&b, &m, 100);
        assert_eq!(released, [("src/old".to_string(), "n1/x".to_string())]);
        assert!(leases.contains(&("src/c".into(), "n1/x".into(), true)));
        assert!(m.notices.is_empty());
    }

    /// #1150 (review of #1223, L2): a lease whose holder is gone (not running in the project, or on a node that started again since
    /// the hub opened) does not keep a path from a later board's running holder: `load` would free it and leave the path to no one.
    #[test]
    fn a_merged_lease_of_a_gone_holder_gives_way_to_a_running_one() {
        for (first_holder, running) in [("n1/x", false), ("n3/z", true)] {
            let first = lease_board(json!([merge_lease("src/a", first_holder, 500)]));
            let later = lease_board(json!([merge_lease("src/a", "n2/y", 500)]));
            let b2 = Boards::default();
            b2.node_restarted("n3", 0);
            let m = b2.merge_snapshots(&[first, later], 100, |h| running || h != first_holder);
            let (leases, released) = merged_leases(&b2, &m, 100);
            assert!(
                leases.contains(&("src/a".into(), "n2/y".into(), true)),
                "{first_holder}: {leases:?}"
            );
            assert_eq!(released, [("src/a".to_string(), first_holder.to_string())]);
            let held = b2.by_project.lock().unwrap()["p"].export_leases("p", 100);
            assert_eq!(held.len(), 1);
            assert_eq!(held[0].1.as_str(), "n2/y");
        }
    }

    /// #1150 (review of #1223, L1): the owner of a done task that got a new id is not told (it no longer works on it).
    #[test]
    fn a_done_task_moved_by_a_merge_tells_no_one() {
        let task = |title: &str, done: bool| json!({"id": "t-1", "title": title, "detail": "", "depends_on": [], "done": done, "owner": "n2/y", "summary": ""});
        let board = |t: Value| {
            json!({"next": 2, "tasks": [t], "leases": []})
                .to_string()
                .into_bytes()
        };
        let b = Boards::default();
        let m = b.merge_snapshots(
            &[
                board(task("first", false)),
                board(task("later, done", true)),
            ],
            0,
            |_| true,
        );
        assert!(m.notices.is_empty(), "{:?}", m.notices);
        assert_eq!(m.restated.len(), 2);
    }

    fn view(online: &[&str]) -> View {
        let mut v = View::default();
        for (i, n) in ["alpha", "beta", "gamma"].iter().enumerate() {
            v.nodes.insert(
                (*n).to_string(),
                NodeView {
                    release_target: String::new(),
                    update_channel: String::new(),
                    update_auto: String::new(),
                    update_auto_off: String::new(),
                    hostname: (*n).into(),
                    display_name: String::new(),
                    os: String::new(),
                    build: String::new(),
                    binary: String::new(),
                    online: online.contains(n),
                    agents_running: 1,
                    terminals_open: 0,
                    memory_used_bytes: 0,
                    last_event_ms: 0,
                    link_generation: 0,
                    forgotten: false,
                    machine: Default::default(),
                    capabilities: None,
                    missing_projects: Vec::new(),
                    root_step: None,
                    agent_namespaces: Default::default(),
                    confinement: Default::default(),
                    typing: None,
                    standby_ready: None,
                    ssh_tunnel: None,
                    cert_ends_at_ms: 0,
                    pauses: Vec::new(),
                    jobs: Vec::new(),
                },
            );
            v.checkouts
                .insert(format!("c{i}"), ((*n).into(), "p".into(), "/p".into()));
            v.agents.insert(
                format!("{n}/a"),
                AgentView {
                    account_id: String::new(),
                    confinement: String::new(),
                    confinement_on_restart: String::new(),
                    kept: 0,
                    restart: None,
                    launch_settings: Vec::new(),
                    run_id: None,
                    started_seq: 0,
                    run_since: 0,
                    awaiting_restart_start: false,
                    node_id: (*n).into(),
                    project_id: "p".into(),
                    worktree_id: String::new(),
                    kind: "shell".into(),
                    state: AgentState::Idle,
                    reported: false,
                    session_id: None,
                    running: true,
                    exit_code: None,
                    input_tokens: 0,
                    output_tokens: 0,
                    model: String::new(),
                    forgotten: false,
                    session: crate::projection::SessionView::default(),
                    parent_agent_id: String::new(),
                    parent_node_id: String::new(),
                    parent_node_agent_id: String::new(),
                    paused: None,
                    interrupted: None,
                    launch_options: Vec::new(),
                    skips_permissions: false,
                    resume_permission_reason: None,
                    always_allowed: Vec::new(),
                    runs_inside: String::new(),
                    shared_items: Vec::new(),
                    browsers: Vec::new(),
                    unread_messages: 0,
                    unread_since_ms: 0,
                    unread_keys: Vec::new(),
                    unread_wake_reason: 0,
                    unread_wake_outcome: 0,
                    unread_wake_turn: 0,
                    unread_box: 0,
                    mesh_reach: String::new(),
                    mesh_reach_reason: String::new(),
                    resources: None,
                    carried_since: None,
                    first_run: None,
                    state_since_ms: 0,
                    resumed: None,
                    activity: None,
                    activity_version: 0,
                },
            );
        }
        v
    }

    fn text(a: &Answer) -> String {
        match &a.verdict {
            Verdict::Done { result, .. } => result["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn a_project_that_becomes_shared_asks_its_nodes_to_join_and_holds_grants_until_they_answer() {
        let b = Boards::new();
        // One node: nothing to join.
        assert!(b.membership(&view(&["alpha"]), 1_000).is_empty());
        // A second node comes online: both are asked.
        let v = view(&["alpha", "beta"]);
        let mut asked = b.membership(&v, 2_000);
        asked.sort();
        assert_eq!(
            asked,
            [
                ("alpha".to_string(), "p".to_string()),
                ("beta".to_string(), "p".to_string())
            ]
        );
        // Nothing changed since: nobody is asked again.
        assert!(b.membership(&v, 2_100).is_empty());
        // While they hand over their work, a lease or a claim is not granted; a list still answers.
        let lease = run(
            &b,
            &v,
            "beta",
            "lease_acquire",
            json!({"paths": ["README.md"], "ttl_s": 60}),
            2_200,
        );
        assert!(
            text(&lease).contains("board.unavailable"),
            "{}",
            text(&lease)
        );
        assert!(!text(&run(&b, &v, "beta", "task_list", json!({}), 2_200))
            .contains("board.unavailable"));
        // Both answered: grants go through.
        b.join_settled("alpha", "p");
        b.join_settled("beta", "p");
        let lease = run(
            &b,
            &v,
            "beta",
            "lease_acquire",
            json!({"paths": ["README.md"], "ttl_s": 60}),
            2_300,
        );
        assert!(text(&lease).contains("lease_id"), "{}", text(&lease));
        // A third node joining an already shared project is asked alone.
        assert_eq!(
            b.membership(&view(&["alpha", "beta", "gamma"]), 3_000),
            [("gamma".to_string(), "p".to_string())]
        );
    }

    #[test]
    fn a_project_that_loses_all_members_asks_both_nodes_when_shared_again() {
        let boards = Boards::new();
        let shared = view(&["alpha", "beta"]);
        let expected = [
            ("alpha".to_string(), "p".to_string()),
            ("beta".to_string(), "p".to_string()),
        ];
        assert_eq!(boards.membership(&shared, 1_000), expected);
        boards.join_settled("alpha", "p");
        boards.join_settled("beta", "p");
        assert!(boards.membership(&View::default(), 2_000).is_empty());
        assert_eq!(boards.membership(&shared, 3_000), expected);
    }

    #[test]
    fn a_node_that_never_answers_holds_grants_only_for_the_join_wait() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        b.membership(&view(&["alpha"]), 0);
        b.membership(&v, 1_000);
        let early = run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["x"], "ttl_s": 60}),
            1_000 + JOIN_WAIT_MS - 1,
        );
        assert!(text(&early).contains("board.unavailable"));
        let late = run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["x"], "ttl_s": 60}),
            1_000 + JOIN_WAIT_MS,
        );
        assert!(text(&late).contains("lease_id"), "{}", text(&late));
    }

    #[test]
    fn f415_join_wait_creation_does_not_overflow_the_clock() {
        let control = Boards::new();
        let shared = view(&["alpha", "beta"]);
        assert_eq!(control.membership(&shared, 1_000).len(), 2);
        println!("CONTROL OK");

        let target = Boards::new();
        let actual = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            target.membership(&shared, u64::MAX - JOIN_WAIT_MS + 1)
        }));
        println!("EXPECTED: membership succeeds");
        println!(
            "ACTUAL: {}",
            if actual.is_ok() {
                "succeeded"
            } else {
                "panicked"
            }
        );
        if actual.is_ok() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(matches!(actual, Ok(pairs) if pairs.len() == 2));
    }

    #[test]
    fn verifies_f415_join_wait_clock_boundaries() {
        for now in [0, u64::MAX - JOIN_WAIT_MS, u64::MAX - JOIN_WAIT_MS + 1] {
            let boards = Boards::new();
            let shared = view(&["alpha", "beta"]);
            assert_eq!(boards.membership(&shared, now).len(), 2);
            assert!(boards.membership(&shared, now).is_empty());
        }
        println!("FIX VERIFIED");
    }

    #[test]
    fn f393_an_ended_join_wait_cannot_return_after_clock_rollback() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        b.membership(&view(&["alpha"]), 0);
        b.membership(&v, 1_000);
        let early = run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["early"], "ttl_s": 60}),
            1_000 + JOIN_WAIT_MS - 1,
        );
        assert!(text(&early).contains("board.unavailable"));
        println!("CONTROL OK");

        let ended = run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["ended"], "ttl_s": 60}),
            1_000 + JOIN_WAIT_MS,
        );
        assert!(text(&ended).contains("lease_id"), "{}", text(&ended));
        let actual = run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["rollback"], "ttl_s": 60}),
            1_001,
        );
        let granted = text(&actual).contains("lease_id");
        println!("EXPECTED: true");
        println!("ACTUAL: {granted}");
        if granted {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(granted, "{}", text(&actual));
    }

    #[test]
    fn verifies_f393_join_wait_deadline_boundaries() {
        fn pending() -> (Boards, View) {
            let boards = Boards::new();
            let shared = view(&["alpha", "beta"]);
            boards.membership(&view(&["alpha"]), 0);
            boards.membership(&shared, 1_000);
            (boards, shared)
        }
        let acquire = |boards: &Boards, shared: &View, path: &str, now| {
            text(&run(
                boards,
                shared,
                "alpha",
                "lease_acquire",
                json!({"paths": [path], "ttl_s": 60}),
                now,
            ))
        };

        let (active, shared) = pending();
        assert!(
            acquire(&active, &shared, "active", 1_000 + JOIN_WAIT_MS - 1)
                .contains("board.unavailable")
        );

        let (exact, shared) = pending();
        assert!(acquire(&exact, &shared, "exact", 1_000 + JOIN_WAIT_MS).contains("lease_id"));
        assert!(acquire(&exact, &shared, "exact-rollback", 1_001).contains("lease_id"));

        let (late, shared) = pending();
        assert!(acquire(&late, &shared, "late", 1_000 + JOIN_WAIT_MS + 500).contains("lease_id"));
        assert!(acquire(&late, &shared, "late-rollback", 1_002).contains("lease_id"));

        let (settled, shared) = pending();
        settled.join_settled("alpha", "p");
        settled.join_settled("beta", "p");
        assert!(acquire(&settled, &shared, "settled", 1_001).contains("lease_id"));
        println!("FIX VERIFIED");
    }

    #[test]
    fn handed_over_work_lands_on_the_board_and_a_conflicting_lease_is_refused_with_both_holders_told(
    ) {
        use agora_protocol::v1::{BoardJoinLease, BoardJoinResult, BoardJoinTask};
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        b.membership(&view(&["alpha"]), 0);
        b.membership(&v, 1_000);
        b.join_settled("beta", "p");
        // beta already holds README.md on the board (it answered first).
        b.join_settled("alpha", "p");
        let held = run(
            &b,
            &v,
            "beta",
            "lease_acquire",
            json!({"paths": ["README.md"], "ttl_s": 600}),
            1_100,
        );
        assert!(text(&held).contains("lease_id"));
        let work = BoardJoinResult {
            leases: vec![
                BoardJoinLease {
                    agent_id: "a".into(),
                    path: "README.md".into(),
                    expires_at_ms: 500_000,
                },
                BoardJoinLease {
                    agent_id: "a".into(),
                    path: "docs".into(),
                    expires_at_ms: 500_000,
                },
                // Already over: dropped.
                BoardJoinLease {
                    agent_id: "a".into(),
                    path: "old".into(),
                    expires_at_ms: 1_000,
                },
            ],
            tasks: vec![BoardJoinTask {
                fields: None,
                task_id: "t-1".into(),
                title: "made alone".into(),
                detail: "d".into(),
                owner_agent_id: "a".into(),
                creator_agent_id: "a".into(),
            }],
        };
        let (events, notices) = b.joined(&v, "alpha", "p", &work, 1_200);
        assert!(!events.is_empty());
        let bodies: Vec<(String, Value)> = notices
            .iter()
            .map(|n| {
                (
                    format!("{}/{}", n.to_node, n.to_agent),
                    serde_json::from_str(&n.body).unwrap(),
                )
            })
            .collect();
        assert!(bodies.contains(&(
            "alpha/a".into(),
            json!({"board": "lease_refused", "path": "README.md", "holder": "beta/a"})
        )));
        assert!(bodies.contains(&(
            "beta/a".into(),
            json!({"board": "lease_conflict", "path": "README.md", "other": "alpha/a"})
        )));
        let moved = bodies
            .iter()
            .find(|(_, b)| b["board"] == "task_moved")
            .unwrap();
        assert_eq!(moved.0, "alpha/a");
        assert_eq!(moved.1["from"], "t-1");
        // On the board: the task, claimed by its owner under the new id; `docs` held by alpha; README.md still beta's only.
        let list = text(&run(&b, &v, "beta", "task_list", json!({}), 1_300));
        assert!(
            list.contains("made alone") && list.contains("alpha/a"),
            "{list}"
        );
        assert!(list.contains(moved.1["to"].as_str().unwrap()));
        let docs = run(
            &b,
            &v,
            "beta",
            "lease_acquire",
            json!({"paths": ["docs/x.md"], "ttl_s": 60}),
            1_300,
        );
        assert!(text(&docs).contains("alpha/a"), "{}", text(&docs));
        let readme = run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["README.md"], "ttl_s": 60}),
            1_300,
        );
        assert!(text(&readme).contains("beta/a"), "{}", text(&readme));
    }

    #[test]
    fn a_task_whose_agents_ended_still_lands_and_a_handed_over_lease_is_capped() {
        use agora_protocol::v1::{BoardJoinLease, BoardJoinResult, BoardJoinTask};
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        b.membership(&view(&["alpha"]), 0);
        b.membership(&v, 1_000);
        let work = BoardJoinResult {
            leases: vec![BoardJoinLease {
                agent_id: "a".into(),
                path: "far".into(),
                expires_at_ms: u64::MAX,
            }],
            tasks: vec![BoardJoinTask {
                fields: None,
                task_id: "t-9".into(),
                title: "x".repeat(100_000),
                detail: String::new(),
                // Neither runs on alpha any more.
                owner_agent_id: "gone".into(),
                creator_agent_id: "gone".into(),
            }],
        };
        let (_, notices) = b.joined(&v, "alpha", "p", &work, 2_000);
        // Nobody to tell: the owner ended; the task is on the board, open, made by the board, its title cut.
        assert!(notices.is_empty(), "{notices:?}");
        let list: Value =
            serde_json::from_str(&text(&run(&b, &v, "beta", "task_list", json!({}), 2_100)))
                .unwrap();
        let t = &list[0];
        assert_eq!(t["status"], "open");
        assert!(t["title"].as_str().unwrap().len() < 100_000);
        // The lease runs at most MAX_JOIN_LEASE_MS (beta answers too, so grants are decided again).
        b.join_settled("beta", "p");
        let held = text(&run(
            &b,
            &v,
            "beta",
            "lease_acquire",
            json!({"paths": ["far"], "ttl_s": 1}),
            2_100,
        ));
        let e: Value = serde_json::from_str(&held).unwrap();
        assert_eq!(
            e["error"]["params"]["expires_at"],
            json!(2_000 + MAX_JOIN_LEASE_MS),
            "{held}"
        );
    }

    /// t-568: an agent's own task creations are rate-limited, but a node's tasks handed over in a join all land at once (the node
    /// already let them go), past that rate.
    #[test]
    fn a_join_lands_more_tasks_than_an_agent_may_create_in_a_minute() {
        use agora_protocol::v1::{BoardJoinResult, BoardJoinTask};
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        b.membership(&view(&["alpha"]), 0);
        b.membership(&v, 1_000);
        let per_minute = agora_mesh::broker::Limits::default().tasks_per_window;
        let work = BoardJoinResult {
            leases: Vec::new(),
            tasks: (0..per_minute + 10)
                .map(|i| BoardJoinTask {
                    fields: None,
                    task_id: format!("t-{i}"),
                    title: format!("task {i}"),
                    detail: String::new(),
                    owner_agent_id: String::new(),
                    creator_agent_id: "gone".into(),
                })
                .collect(),
        };
        let _ = b.joined(&v, "alpha", "p", &work, 2_000);
        let list: Value =
            serde_json::from_str(&text(&run(&b, &v, "beta", "task_list", json!({}), 2_100)))
                .unwrap();
        assert_eq!(list.as_array().unwrap().len(), per_minute + 10);
    }

    #[test]
    fn joins_one_after_another_do_not_hold_grants_longer_than_one_wait() {
        let b = Boards::new();
        b.membership(&view(&["alpha"]), 0);
        b.membership(&view(&["alpha", "beta"]), 1_000);
        // gamma joins while alpha and beta still have not answered: the hold keeps its first end.
        let v = view(&["alpha", "beta", "gamma"]);
        assert_eq!(
            b.membership(&v, 4_000),
            [("gamma".to_string(), "p".to_string())]
        );
        let at_end = run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["y"], "ttl_s": 60}),
            1_000 + JOIN_WAIT_MS,
        );
        assert!(text(&at_end).contains("lease_id"), "{}", text(&at_end));
    }

    #[test]
    fn a_new_join_does_not_restart_expired_waits() {
        let b = Boards::new();
        let initial = view(&["alpha", "beta"]);
        let next = view(&["alpha", "beta", "gamma"]);
        let start = 1_000;
        b.membership(&initial, start);
        assert_eq!(
            b.membership(&next, start + JOIN_WAIT_MS),
            [("gamma".into(), "p".into())]
        );
        assert!(b.joining("p", start + JOIN_WAIT_MS));
        b.join_settled("gamma", "p");
        assert!(!b.joining("p", start + JOIN_WAIT_MS + 1));
    }

    fn run(b: &Boards, v: &View, node: &str, tool: &str, args: Value, now: u64) -> Answer {
        b.call(v, node, "a", "p", tool, &args.to_string(), now)
    }

    fn code(a: &Answer) -> String {
        let Verdict::Done { result, .. } = &a.verdict else {
            panic!("{:?}", a.verdict)
        };
        let text = result["content"][0]["text"].as_str().unwrap();
        serde_json::from_str::<Value>(text).unwrap()["error"]["code"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }

    fn handed_off_task() -> (Boards, View, String, Handoff) {
        let boards = Boards::new();
        let shared = view(&["alpha", "beta", "gamma"]);
        let made = run(
            &boards,
            &shared,
            "alpha",
            "task_create",
            json!({"title": "target", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(
            &boards,
            &shared,
            "alpha",
            "task_claim",
            json!({"task_id": id}),
            2,
        );
        let handoff = run(
            &boards,
            &shared,
            "alpha",
            "handoff",
            json!({"to": "beta/a", "task_id": id, "summary": "s", "refs": []}),
            3,
        )
        .handoff
        .unwrap();
        (boards, shared, id, handoff)
    }

    fn saved_task<'a>(snapshot: &'a Value, id: &str) -> &'a Value {
        snapshot["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|task| task["id"] == id)
            .unwrap()
    }

    /// The flow's own give-back (a Blocked card, ADR-0169) is stored with `released_by = "flow"`, the board's own name for it
    /// (`Mesh::FLOW_RELEASER`): the hub must restore such a board after a restart, not refuse the whole board (`board.unavailable`).
    /// A name that is neither empty, "flow" nor `node/agent` is still refused.
    #[test]
    fn a_board_with_a_flow_give_back_is_restored_and_a_bare_releaser_is_not() {
        use agora_protocol::v1::TaskFields;
        let stored = |released_by: &str| {
            let fields = TaskFields {
                release_reason: "The tests failed.".into(),
                released_by: released_by.into(),
                ..Default::default()
            };
            json!({"next": 2, "leases": [], "tasks": [{
                "id": "t-1", "title": "a task", "detail": "", "depends_on": [],
                "done": false, "owner": null, "summary": null, "fields": fields.encode_to_vec()
            }]})
            .to_string()
        };
        for ok in ["flow", "alpha/a"] {
            let board = Boards::new();
            board.load("p", stored(ok).as_bytes(), 0);
            assert!(board.has("p"), "released_by {ok:?} must restore");
        }
        let board = Boards::new();
        board.load("p", stored("bare").as_bytes(), 0);
        assert!(!board.has("p"), "a bare agent name is not a releaser");
    }

    #[test]
    fn stored_task_fields_round_trip_without_changing_legacy_rows() {
        use agora_protocol::v1::{TaskFields, TaskPriority};

        let board = Boards::new();
        let fields = TaskFields {
            priority: TaskPriority::High.into(),
            labels: vec!["docs".into()],
            rank: 20,
            created_by: "owner".into(),
            release_reason: "moving to another task".into(),
            released_by: "alpha/a".into(),
            ..Default::default()
        };
        let row = |id: &str| {
            json!({
                "id": id, "title": "a task", "detail": "", "depends_on": [],
                "done": false, "owner": null, "summary": null
            })
        };
        let mut shaped = row("t-2");
        shaped["fields"] = json!(fields.encode_to_vec());
        let stored = json!({"next": 3, "tasks": [row("t-1"), shaped], "leases": []});

        board.load("p", stored.to_string().as_bytes(), 0);

        let snapshot: Value = serde_json::from_slice(&board.snapshot("p", 0).unwrap()).unwrap();
        assert_eq!(saved_task(&snapshot, "t-2")["fields"], shaped["fields"]);
        assert!(saved_task(&snapshot, "t-1").get("fields").is_none());
    }

    /// ADR-0155 (t-2931 slice 3a): a stored board brings its team back at its version; a damaged team is left out and the board kept;
    /// two stored boards of one project merge to the team at the higher version.
    #[test]
    fn a_stored_board_brings_its_team_back() {
        let leader = serde_json::json!({
            "version": 4,
            "members": [{"node": "n1", "agent": "a", "first_run": "01".repeat(16), "role": "leader", "binding": null}],
        });
        let stored = |team: Value| {
            json!({"next": 2, "tasks": [{"id": "t-1", "title": "a task", "detail": "", "depends_on": [], "done": false}],
                   "leases": [], "team": team})
        };
        let board = Boards::new();
        board.load("p", stored(leader.clone()).to_string().as_bytes(), 0);
        let again: Value = serde_json::from_slice(&board.snapshot("p", 0).unwrap()).unwrap();
        assert_eq!(again["team"], leader);
        let mut broken = leader.clone();
        broken["members"][0]["role"] = json!("boss");
        let board = Boards::new();
        board.load("p", stored(broken).to_string().as_bytes(), 0);
        assert!(board.has("p"), "the board stays");
        let again: Value = serde_json::from_slice(&board.snapshot("p", 0).unwrap()).unwrap();
        assert!(again.get("team").is_none());
        let mut later = leader.clone();
        later["version"] = json!(9);
        let merged = Boards::new().merge_snapshots(
            &[
                stored(leader).to_string().into_bytes(),
                stored(later.clone()).to_string().into_bytes(),
            ],
            0,
            |_| false,
        );
        let merged: Value = serde_json::from_slice(&merged.bytes).unwrap();
        assert_eq!(merged["team"], later);
    }

    #[test]
    fn one_shared_board_decision_writes_both_reviews() {
        one_decision_writes_both_reviews(true);
        one_decision_writes_both_reviews(false);
    }

    /// The review is done either way (t-6675); the work only when it is accepted.
    fn one_decision_writes_both_reviews(accept: bool) {
        use agora_protocol::v1::TaskReviewState;

        let boards = Boards::new();
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let author = AgentId::new("n1/author");
        let reviewer = AgentId::new("n2/reviewer");
        for (node, id) in [("n1", &author), ("n2", &reviewer)] {
            mesh.register(AgentInfo {
                id: id.clone(),
                kind: "test".into(),
                node: node.into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "working".into(),
            });
        }
        let work = mesh.task_create(&author, "work", "", &[]).unwrap();
        mesh.task_claim(&author, work.as_str()).unwrap();
        mesh.task_complete(&author, work.as_str(), "done").unwrap();
        let review = mesh.flow_create_review("p", work.as_str(), 2).unwrap();
        mesh.flow_dispatch("p", &reviewer, review.as_str(), None, None, None)
            .unwrap();
        mesh.task_complete(&reviewer, review.as_str(), "review checked")
            .unwrap();
        mesh.take_events();
        boards.by_project.lock().unwrap().insert("p".into(), mesh);

        let answer = match accept {
            true => agora_mesh::broker::ReviewAnswer::Accept,
            false => agora_mesh::broker::ReviewAnswer::Return { note: "" },
        };
        let events = boards
            .review_decide("p", work.as_str(), 1, "person", answer, 10, false)
            .unwrap();
        for (task, done) in [(&work, accept), (&review, true)] {
            assert!(events.iter().any(|event| matches!(
                event,
                Body::TaskChanged(change) if change.task_id == task.as_str() && change.done == done
            )));
        }
        let reopened = Boards::new();
        reopened.load("p", &boards.snapshot("p", 11).unwrap(), 11);
        for task in [&work, &review] {
            let report = reopened
                .board_task("p", task.as_str())
                .unwrap()
                .review
                .unwrap()
                .metadata;
            let decided = if accept {
                TaskReviewState::Accepted
            } else {
                TaskReviewState::Returned
            };
            assert_eq!(report.state(), decided);
            assert_eq!(report.reviewer_id, "person");
            assert_eq!(report.decided_at_ms, 10);
        }
        let status = reopened.board_task("p", review.as_str()).unwrap().status;
        assert_eq!(status, agora_mesh::broker::TaskStatus::Done);
    }

    /// ADR-0155 (t-2931 slice 3d-1): a stored board brings back who held each task and which task a review task reviews, so a hub
    /// restart keeps former holders from reviewing; a value the hub does not write refuses the board; a merge renames a link with its
    /// task.
    #[test]
    fn a_stored_board_keeps_its_review_provenance() {
        let held = json!({"agents": ["n1/a", "n2/b"], "overflow": false});
        let task = |id: &str| json!({"id": id, "title": "a task", "detail": "", "depends_on": [], "done": false});
        let mut work = task("t-1");
        work["holders"] = held.clone();
        let mut review = task("t-2");
        review["reviews"] = json!("t-1");
        review["authors"] = held.clone();
        let stored = json!({"next": 3, "tasks": [work.clone(), review.clone()], "leases": [], "provenance": 1});
        let board = Boards::new();
        board.load("p", stored.to_string().as_bytes(), 0);
        let again: Value = serde_json::from_slice(&board.snapshot("p", 0).unwrap()).unwrap();
        assert_eq!(saved_task(&again, "t-1")["holders"], held);
        assert_eq!(saved_task(&again, "t-2")["reviews"], json!("t-1"));
        assert_eq!(saved_task(&again, "t-2")["authors"], held);
        assert!(saved_task(&again, "t-2").get("holders").is_none());
        // A board stored before provenance (no marker): who held its cards is forgotten, so each is held by unknown agents (nobody
        // may review it), and it is stored again marked and closed.
        let board = Boards::new();
        board.load(
            "p",
            json!({"next": 2, "tasks": [task("t-1")], "leases": []})
                .to_string()
                .as_bytes(),
            0,
        );
        let again: Value = serde_json::from_slice(&board.snapshot("p", 0).unwrap()).unwrap();
        assert_eq!(again["provenance"], json!(1));
        assert_eq!(
            saved_task(&again, "t-1")["holders"],
            json!({"agents": [], "overflow": true})
        );
        // A damaged holder list refuses the board.
        let mut damaged = work.clone();
        damaged["holders"] = json!({"agents": ["no-machine"], "overflow": false});
        let board = Boards::new();
        board.load(
            "p",
            json!({"next": 2, "tasks": [damaged], "leases": [], "provenance": 1})
                .to_string()
                .as_bytes(),
            0,
        );
        assert!(!board.has("p"));
        // Merged with a board whose t-1 and t-2 are taken: the review link follows t-2's own t-1 to its new id.
        let other =
            json!({"next": 3, "tasks": [task("t-1"), task("t-2")], "leases": [], "provenance": 1});
        let merged = Boards::new().merge_snapshots(
            &[
                other.to_string().into_bytes(),
                stored.to_string().into_bytes(),
            ],
            0,
            |_| false,
        );
        let merged: Value = serde_json::from_slice(&merged.bytes).unwrap();
        let rows = merged["tasks"].as_array().unwrap();
        let moved_review = rows.iter().find(|t| t["authors"] == held).unwrap();
        let moved_work = rows.iter().find(|t| t["holders"] == held).unwrap();
        assert_eq!(moved_review["reviews"], moved_work["id"]);
        assert_ne!(moved_work["id"], json!("t-1"));
    }

    #[test]
    fn a_merged_review_keeps_the_reference_to_its_purged_task() {
        let authors = json!({"agents": ["n1/a"], "overflow": false});
        let review = json!({"id": "t-2", "title": "Review", "detail": "", "depends_on": [], "done": false, "reviews": "t-1", "authors": authors});
        let own = json!({"next": 3, "tasks": [review], "leases": [], "provenance": 1})
            .to_string()
            .into_bytes();
        let boards = Boards::new();
        boards.load("p", &own, 0);
        let single: Value = serde_json::from_slice(&boards.snapshot("p", 0).unwrap()).unwrap();
        assert_eq!(saved_task(&single, "t-2")["reviews"], "t-1");

        for id in ["t-1", "t-3"] {
            let other_task =
                json!({"id": id, "title": "Other", "detail": "", "depends_on": [], "done": false});
            let other = json!({"next": 4, "tasks": [other_task], "leases": [], "provenance": 1})
                .to_string()
                .into_bytes();
            let merged = boards.merge_snapshots(&[own.clone(), other], 0, |_| false);
            let merged: Value = serde_json::from_slice(&merged.bytes).unwrap();
            let review = saved_task(&merged, "t-2");
            assert!(
                review["reviews"].is_string(),
                "merged review lost its archived reference"
            );
            let expected = if id == "t-1" { "t-4" } else { "t-1" };
            assert_eq!(review["reviews"], expected);
            assert_eq!(review["authors"], authors);
            assert!(merged["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .all(|task| task["id"] != expected));
        }
    }

    /// ADR-0155 (t-3069): the shared board writes its project's team, so it answers `team_status` and `team_role`, the caller as its own
    /// machine announced it (the view's first run of that machine's agent, never a word of the call), and its `task_create` takes a
    /// review link. A project that is not shared answers neither.
    #[test]
    fn a_shared_board_answers_the_team_tools_for_the_caller_its_machine_announced_and_takes_review_links(
    ) {
        use agora_core::team::{AgentIdentity, Role};
        let mut v = view(&["alpha", "beta"]);
        v.agents.get_mut("alpha/a").unwrap().first_run = Some([1; 16]);
        let b = Boards::new();
        let developer = AgentIdentity {
            node: agora_core::NodeId::new("alpha"),
            agent: AgentId::new("a"),
            first_run: agora_core::RunId::new([1; 16]),
        };
        b.change_team("p", |team| {
            agora_mesh::broker::team::set_role(team, 0, &developer, Some(Role::Developer), None)
        })
        .unwrap();
        let answer = |a: &Answer| serde_json::from_str::<Value>(&text(a)).unwrap();
        let status = answer(&run(&b, &v, "alpha", "team_status", json!({}), 0));
        assert_eq!(status["team_version"], 1, "{status}");
        assert_eq!(status["members"].as_array().unwrap().len(), 1);
        assert_eq!(
            status["you"],
            json!({"role": "developer", "bound": false, "identity_known": true})
        );
        let role = answer(&run(&b, &v, "alpha", "team_role", json!({}), 0));
        assert_eq!(role["role"], "developer", "{role}");
        assert!(role["instructions"].as_str().is_some_and(|t| !t.is_empty()));
        // beta's agent `a` has the same name, and no first run its machine announced: it is nobody in the team.
        let other = answer(&run(&b, &v, "beta", "team_status", json!({}), 0));
        assert_eq!(
            other["you"],
            json!({"role": null, "bound": false, "identity_known": false})
        );

        let work = answer(&run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "work"}),
            0,
        ));
        let work = work["task_id"].as_str().unwrap().to_string();
        let review = run(
            &b,
            &v,
            "beta",
            "task_create",
            json!({"title": "review", "reviews": work}),
            0,
        );
        assert!(
            matches!(
                review.verdict,
                Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{}",
            text(&review)
        );
        let rows = answer(&run(&b, &v, "beta", "task_list", json!({}), 0));
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|t| t["reviews"] == json!(work)),
            "{rows}"
        );

        // One machine and no work on the board: not shared, so the node's own broker answers.
        let alone = view(&["alpha"]);
        let fresh = Boards::new();
        assert!(matches!(
            run(&fresh, &alone, "alpha", "team_status", json!({}), 0).verdict,
            Verdict::NotShared
        ));
    }

    /// ADR-0115 with ADR-0155 (agora-ac's P4 on 3d-1): two spellings' boards each holding a task t-1 with its own holders merge into
    /// two tasks (the second renamed), and each keeps every holder it had: a merge never joins two tasks, so no holder is lost, and an
    /// overflow stays.
    /// agora-ac's F1 on 3d-1: merging a board stored before provenance with a marked one closes only the old board's cards.
    #[test]
    fn a_merge_closes_only_the_cards_of_a_board_stored_before_provenance() {
        let task = |id: &str| json!({"id": id, "title": "a task", "detail": "", "depends_on": [], "done": false});
        let mut held = task("t-2");
        held["holders"] = json!({"agents": ["n1/a"], "overflow": false});
        let old = json!({"next": 2, "tasks": [task("t-1")], "leases": []});
        let new = json!({"next": 3, "tasks": [held], "leases": [], "provenance": 1});
        let merged = Boards::new().merge_snapshots(
            &[old.to_string().into_bytes(), new.to_string().into_bytes()],
            0,
            |_| false,
        );
        let merged: Value = serde_json::from_slice(&merged.bytes).unwrap();
        assert_eq!(merged["provenance"], json!(1));
        assert_eq!(
            saved_task(&merged, "t-1")["holders"],
            json!({"agents": [], "overflow": true})
        );
        assert_eq!(
            saved_task(&merged, "t-2")["holders"],
            json!({"agents": ["n1/a"], "overflow": false})
        );
    }

    #[test]
    fn merged_spellings_keep_every_tasks_holders() {
        let task = |holders: Value| json!({"id": "t-1", "title": "a task", "detail": "", "depends_on": [], "done": false, "holders": holders});
        let one = json!({"agents": ["n1/a"], "overflow": false});
        let two = json!({"agents": ["n2/b"], "overflow": true});
        let boards = [
            json!({"next": 2, "tasks": [task(one.clone())], "leases": [], "provenance": 1})
                .to_string()
                .into_bytes(),
            json!({"next": 2, "tasks": [task(two.clone())], "leases": [], "provenance": 1})
                .to_string()
                .into_bytes(),
        ];
        let merged = Boards::new().merge_snapshots(&boards, 0, |_| false);
        let board = Boards::new();
        board.load("p", &merged.bytes, 0);
        let again: Value = serde_json::from_slice(&board.snapshot("p", 0).unwrap()).unwrap();
        let mut kept: Vec<Value> = again["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["holders"].clone())
            .collect();
        kept.sort_by_key(|h| h.to_string());
        assert_eq!(kept, [one, two]);
    }

    #[test]
    fn invalid_stored_task_fields_do_not_partly_restore_the_board() {
        let board = Boards::new();
        let stored = json!({
            "next": 3,
            "tasks": [
                {"id": "t-1", "title": "first", "detail": "", "depends_on": [], "done": false},
                {"id": "t-2", "title": "second", "detail": "", "depends_on": [], "done": false,
                 "fields": [256]}
            ],
            "leases": []
        });

        board.load("p", stored.to_string().as_bytes(), 0);

        assert!(!board.has("p"));
    }

    #[test]
    fn workspace_status_lists_the_projects_agents_on_online_nodes_with_their_board_work() {
        let b = Boards::new();
        let mut v = view(&["alpha", "beta"]);
        v.agents.get_mut("beta/a").unwrap().state = AgentState::Working;
        v.agents.get_mut("beta/a").unwrap().parent_agent_id = "beta/boss".into();
        // Not shared: the node answers from its own broker.
        let single = view(&["alpha"]);
        assert_eq!(
            run(&b, &single, "alpha", "workspace_status", json!({}), 1).verdict,
            Verdict::NotShared
        );
        let t = run(
            &b,
            &v,
            "beta",
            "task_create",
            json!({"title": "ship it"}),
            1,
        );
        let tid = serde_json::from_str::<Value>(&text(&t)).unwrap()["task_id"].clone();
        run(&b, &v, "beta", "task_claim", json!({"task_id": tid}), 2);
        run(
            &b,
            &v,
            "beta",
            "lease_acquire",
            json!({"paths": ["src/a.rs"], "ttl_s": 60}),
            3,
        );
        let a = run(&b, &v, "alpha", "workspace_status", json!({}), 1_000);
        let st: Value = serde_json::from_str(&text(&a)).unwrap();
        assert_eq!(st["machines_online"], 2);
        let agents = st["agents"].as_array().unwrap();
        // gamma is offline: its agent is not listed.
        assert_eq!(agents.len(), 2, "{st}");
        let beta = agents.iter().find(|r| r["id"] == "beta/a").unwrap();
        assert_eq!(beta["state"], "working");
        assert_eq!(beta["task"], "ship it");
        assert_eq!(beta["holds"], 1);
        assert_eq!(beta["parent"], "beta/boss");
        assert_eq!(st["open_tasks"][0]["owner"], "beta/a");
        assert_eq!(st["leases"][0]["path"], "src/a.rs");
        assert_eq!(st["leases"][0]["ttl"], 60);
    }

    /// t-6692: `workspace_status` lists at most 20 leases (and cuts a path to 512 bytes), so a node could not tell that a path was
    /// unleased once a project held that many. `leases_covering` answers for the paths the node names, whatever the count.
    #[test]
    fn leases_covering_finds_every_lease_that_covers_a_path_however_many_the_project_holds() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        assert!(!b.membership(&v, 1_000).is_empty());
        b.join_settled("alpha", "p");
        b.join_settled("beta", "p");
        for i in 0..25 {
            let a = run(
                &b,
                &v,
                "beta",
                "lease_acquire",
                json!({"paths": [format!("src/f{i:02}.rs")], "ttl_s": 600}),
                2_000,
            );
            assert!(text(&a).contains("lease_id"), "{}", text(&a));
        }
        let folder = run(
            &b,
            &v,
            "beta",
            "lease_acquire",
            json!({"paths": ["lib"], "ttl_s": 600}),
            2_000,
        );
        assert!(text(&folder).contains("lease_id"), "{}", text(&folder));
        // The premise: the plain view stops at 20.
        let status: Value = serde_json::from_str(&text(&run(
            &b,
            &v,
            "alpha",
            "workspace_status",
            json!({}),
            3_000,
        )))
        .unwrap();
        assert_eq!(status["leases"].as_array().unwrap().len(), 20);
        let covering = |node: &str, paths: Value| -> Value {
            let a = run(
                &b,
                &v,
                node,
                agora_mesh::awareness::LEASES_COVERING_TOOL,
                json!({ "paths": paths }),
                3_000,
            );
            serde_json::from_str(&text(&a)).unwrap()
        };
        let paths_of = |r: &Value| -> Vec<String> {
            let mut p: Vec<String> = r["leases"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["path"].as_str().unwrap().to_string())
                .collect();
            p.sort();
            p
        };
        // The 25th lease, past the 20 the plain view lists, is found; so is its owner and time.
        let last = covering("alpha", json!(["src/f24.rs"]));
        assert_eq!(paths_of(&last), ["src/f24.rs"]);
        assert_eq!(last["leases"][0]["owner"], "beta/a");
        assert_eq!(last["leases"][0]["ttl"], 600 - 1);
        assert_eq!(last["truncated"], false);
        // Control: a path nothing covers, and no path at all.
        assert!(paths_of(&covering("alpha", json!(["docs/x.md", "src/f25.rs"]))).is_empty());
        assert!(paths_of(&covering("alpha", json!([]))).is_empty());
        // A folder asked covers every lease below it; a lease on a folder covers a path below it.
        assert_eq!(paths_of(&covering("alpha", json!(["src"]))).len(), 25);
        assert_eq!(paths_of(&covering("beta", json!(["lib/a/b.rs"]))), ["lib"]);
        // Several paths in one call.
        assert_eq!(
            paths_of(&covering(
                "alpha",
                json!(["src/f00.rs", "src/f24.rs", "lib/x"])
            )),
            ["lib", "src/f00.rs", "src/f24.rs"]
        );
    }

    /// t-6692: the tool is for a node's own look and answers only what its input and its scope allow.
    #[test]
    fn leases_covering_refuses_what_is_not_a_bounded_list_of_paths_and_a_node_that_is_not_in_the_project(
    ) {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let tool = agora_mesh::awareness::LEASES_COVERING_TOOL;
        let ask = |node: &str, v: &View, args: Value| {
            b.call(v, node, "a", "p", tool, &args.to_string(), 1_000)
        };
        for bad in [
            json!({}),
            json!({"paths": "src"}),
            json!({"paths": [1]}),
            json!({"paths": [""]}),
            json!({"paths": ["a\u{0}b"]}),
            json!({"paths": ["x".repeat(agora_mesh::awareness::COVER_PATH_BYTES + 1)]}),
            json!({"paths": vec!["a"; agora_mesh::awareness::COVER_PATHS_MAX + 1]}),
        ] {
            assert!(
                matches!(ask("alpha", &v, bad.clone()).verdict, Verdict::Invalid(_)),
                "{bad}"
            );
        }
        // The largest list and path are taken.
        let ok = json!({"paths": vec!["x".repeat(agora_mesh::awareness::COVER_PATH_BYTES); agora_mesh::awareness::COVER_PATHS_MAX]});
        assert!(matches!(
            ask("alpha", &v, ok).verdict,
            Verdict::Done {
                is_error: false,
                ..
            }
        ));
        // A node with no checkout of the project, and a project that is not shared, are not the hub's: the same answer as every board tool.
        assert_eq!(
            ask("gamma", &v, json!({"paths": ["a"]})).verdict,
            Verdict::NotShared
        );
        assert_eq!(
            ask("alpha", &view(&["alpha"]), json!({"paths": ["a"]})).verdict,
            Verdict::NotShared
        );
    }

    /// t-6692: past 64 KiB the answer says so and carries a part, never more.
    #[test]
    fn leases_covering_says_when_its_answer_was_cut() {
        let b = Boards::new();
        let v = view(&["alpha", "beta", "gamma"]);
        assert!(!b.membership(&v, 1_000).is_empty());
        for n in ["alpha", "beta", "gamma"] {
            b.join_settled(n, "p");
        }
        // Each of three agents holds 30 paths of about 1000 bytes: about 90 KiB in all.
        for node in ["alpha", "beta", "gamma"] {
            let paths: Vec<String> = (0..30)
                .map(|i| format!("big/{node}{i:02}/{}", "x".repeat(985)))
                .collect();
            let a = run(
                &b,
                &v,
                node,
                "lease_acquire",
                json!({"paths": paths, "ttl_s": 600}),
                2_000,
            );
            assert!(
                text(&a).contains("lease_id"),
                "{}",
                &text(&a)[..text(&a).len().min(200)]
            );
        }
        let a = run(
            &b,
            &v,
            "alpha",
            agora_mesh::awareness::LEASES_COVERING_TOOL,
            json!({"paths": ["big"]}),
            3_000,
        );
        let t = text(&a);
        let r: Value = serde_json::from_str(&t).unwrap();
        assert_eq!(r["truncated"], true);
        let held = r["leases"].as_array().unwrap().len();
        assert!((1..90).contains(&held), "{held}");
        assert!(
            t.len() <= agora_mesh::awareness::COVER_ANSWER_BYTES + 512,
            "{}",
            t.len()
        );
        // Control: the same call for a folder with one lease below it fits, and its path comes whole (a thousand bytes, not cut to 512).
        let one = run(
            &b,
            &v,
            "alpha",
            agora_mesh::awareness::LEASES_COVERING_TOOL,
            json!({"paths": ["big/alpha00"]}),
            3_000,
        );
        let one: Value = serde_json::from_str(&text(&one)).unwrap();
        assert_eq!(
            (one["leases"].as_array().unwrap().len(), &one["truncated"]),
            (1, &json!(false))
        );
        assert!(one["leases"][0]["path"].as_str().unwrap().len() > 512);
    }

    #[test]
    fn one_online_node_is_not_a_shared_project_and_a_node_cannot_use_a_project_it_has_no_checkout_of(
    ) {
        let b = Boards::new();
        let v = view(&["alpha"]);
        let a = run(&b, &v, "alpha", "task_list", json!({}), 1);
        assert_eq!(a.verdict, Verdict::NotShared);
        let v = view(&["alpha", "beta"]);
        let a = b.call(&v, "gamma", "a", "p", "task_list", "{}", 1);
        assert_eq!(a.verdict, Verdict::NotShared);
        let a = b.call(&v, "alpha", "a", "p", "send_message", "{}", 1);
        assert!(matches!(a.verdict, Verdict::Invalid(_)));
        let a = b.call(&v, "alpha", "a", "p", "task_list", "[1]", 1);
        assert!(matches!(a.verdict, Verdict::Invalid(_)));
    }

    /// ADR-0147 Amendment B (t-3966): each channel post gets its own id, written once for all of its copies.
    #[test]
    fn each_channel_post_gets_its_own_post_id() {
        let b = Boards::new();
        let v = view(&["alpha", "beta", "gamma"]);
        let send = |seq| {
            run(
                &b,
                &v,
                "alpha",
                "send_message",
                json!({"to": "#all", "body": "hi"}),
                seq,
            )
            .fanout
            .expect("sent")
        };
        let (one, two) = (send(1), send(2));
        assert_eq!(one.targets.len(), 2, "one post, two copies");
        assert!(agora_protocol::is_post_id(&one.post_id));
        assert!(agora_protocol::is_post_id(&two.post_id));
        assert_ne!(one.post_id, two.post_id);
    }

    /// Codex review of #793 (F1221 on the hub): a shared project's `#channel` has the broker's content rules. Refs together over the
    /// body limit are `mesh.body_too_large` with nothing fanned out (the receiving nodes would refuse every copy, unreported); refs
    /// exactly at the limit go out; a ref that is not a string is an invalid call, not silently dropped.
    #[test]
    fn a_shared_channel_refuses_refs_over_the_body_limit_before_fanout() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let max = Limits::default().max_body_bytes;
        let refs = |total: usize| json!(["x".repeat(total - max / 2), "y".repeat(max / 2)]);
        let over = run(
            &b,
            &v,
            "alpha",
            "send_message",
            json!({"to": "#all", "body": "hi", "refs": refs(max + 1)}),
            1,
        );
        assert_eq!(code(&over), "mesh.body_too_large", "{}", text(&over));
        assert!(over.fanout.is_none());
        let at = run(
            &b,
            &v,
            "alpha",
            "send_message",
            json!({"to": "#all", "body": "hi", "refs": refs(max)}),
            2,
        );
        assert_eq!(code(&at), "", "{}", text(&at));
        let f = at.fanout.expect("refs at the limit are sent");
        assert_eq!(f.refs.iter().map(String::len).sum::<usize>(), max);
        assert_eq!(f.targets, [("beta".to_string(), "a".to_string())]);
        // ADR-0147 Amendment B (t-3966): the post has one id for all its copies, and the next post another.
        assert!(agora_protocol::is_post_id(&f.post_id), "{}", f.post_id);
        let not_text = run(
            &b,
            &v,
            "alpha",
            "send_message",
            json!({"to": "#all", "body": "hi", "refs": ["ok", 1]}),
            3,
        );
        assert!(
            matches!(not_text.verdict, Verdict::Invalid(_)),
            "{:?}",
            not_text.verdict
        );
        assert!(not_text.fanout.is_none());
        // The hub is the last guard for the same argument types as the broker: a `reply_to` that is not a string is invalid.
        let bad_reply = run(
            &b,
            &v,
            "alpha",
            "send_message",
            json!({"to": "#all", "body": "hi", "reply_to": 5}),
            4,
        );
        assert!(
            matches!(bad_reply.verdict, Verdict::Invalid(_)),
            "{:?}",
            bad_reply.verdict
        );
        assert!(bad_reply.fanout.is_none());
    }

    /// Codex review of #793: receivers get `[#channel] body`, and each refuses a body over the limit, so the hub checks that text,
    /// not the raw body: exactly at the limit it goes out, one byte over it is `mesh.body_too_large` with nothing fanned out.
    #[test]
    fn a_shared_channel_checks_the_body_receivers_will_see() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let max = Limits::default().max_body_bytes;
        let room = max - "[#all] ".len();
        let at = run(
            &b,
            &v,
            "alpha",
            "send_message",
            json!({"to": "#all", "body": "x".repeat(room)}),
            1,
        );
        assert_eq!(code(&at), "", "{}", text(&at));
        assert_eq!(at.fanout.expect("at the limit it is sent").body.len(), max);
        let over = run(
            &b,
            &v,
            "alpha",
            "send_message",
            json!({"to": "#all", "body": "x".repeat(room + 1)}),
            2,
        );
        assert_eq!(code(&over), "mesh.body_too_large", "{}", text(&over));
        assert!(over.fanout.is_none());
    }

    #[test]
    fn a_handoff_to_an_agent_on_the_callers_own_node_is_delivered() {
        let b = Boards::new();
        let mut v = view(&["alpha", "beta"]);
        // A second agent on alpha, as sync registers it: the hub-wide id names the agent.
        let twin = v.agents.get("alpha/a").unwrap().clone();
        v.agents.insert("alpha/b".to_string(), twin);
        let a = run(
            &b,
            &v,
            "alpha",
            "handoff",
            json!({"to": "alpha/b", "summary": "s", "refs": []}),
            1,
        );
        assert_eq!(code(&a), "", "{}", text(&a));
        let h = a.handoff.expect("the handoff must be accepted");
        assert_eq!((h.to_node.as_str(), h.to_agent.as_str()), ("alpha", "b"));
    }

    /// t-6322 (ADR-0167 Amendment B, step 2b-2b): an agent stopped by its own end whose node said `resume` for it stays on the board
    /// as dormant: a handoff holds the task for it and is delivered to its node; when the word clears (its dormancy ended without a
    /// resume) it leaves the board and the task is open again. Without the word, or from another node, a stopped agent takes nothing.
    #[test]
    fn a_task_handed_to_a_dormant_agent_on_another_node_is_held_until_its_dormancy_ends() {
        let b = Boards::new();
        let mut v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "t", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let task = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": task}), 2);
        // beta/a ended by itself; its node has not said `resume` yet: a stopped agent takes no handoff.
        {
            let beta = v.agents.get_mut("beta/a").unwrap();
            beta.running = false;
            beta.exit_code = Some(0);
            beta.run_id = Some([7; 16]);
        }
        let refused = run(
            &b,
            &v,
            "alpha",
            "handoff",
            json!({"to": "beta/a", "task_id": task, "summary": "s"}),
            3,
        );
        assert_eq!(
            code(&refused),
            "mesh.recipient_unknown",
            "{}",
            text(&refused)
        );
        // Its node said `resume`: held for it, and the handoff goes to beta.
        v.agents.get_mut("beta/a").unwrap().mesh_reach = agora_mesh::broker::REACH_RESUME.into();
        let held = run(
            &b,
            &v,
            "alpha",
            "handoff",
            json!({"to": "beta/a", "task_id": task, "summary": "s"}),
            4,
        );
        assert_eq!(code(&held), "", "{}", text(&held));
        let h = held.handoff.expect("delivered to its node");
        assert_eq!((h.to_node.as_str(), h.to_agent.as_str()), ("beta", "a"));
        let owner = |b: &Boards, v: &View, now| {
            let listed = run(b, v, "alpha", "task_list", json!({"task_id": task}), now);
            let Verdict::Done { result, .. } = listed.verdict else {
                panic!()
            };
            agora_mesh::mcp::tool_result_value(&result)
                .unwrap()
                .to_string()
        };
        assert!(owner(&b, &v, 5).contains("beta/a"), "{}", owner(&b, &v, 5));
        // The word cleared (a forget, the dormancy's time): it leaves the board and the task is open again.
        v.agents.get_mut("beta/a").unwrap().mesh_reach.clear();
        assert!(!owner(&b, &v, 6).contains("beta/a"), "{}", owner(&b, &v, 6));
    }

    /// t-6322 (step 2b-2b): a queued task acceptance is sent to its parent while it runs, or while it is dormant on its node for the
    /// run the acceptance names, or waits in a pause (ADR-0210); a stopped one without the word, or another run, waits.
    #[test]
    fn a_task_acceptance_is_sent_to_a_dormant_parent_for_its_run() {
        let mut v = view(&["alpha", "beta"]);
        let parent = agora_mesh::broker::ReviewParent {
            node_id: "beta".into(),
            agent_id: "a".into(),
            run_id: [7; 16],
            project_id: "p".into(),
        };
        let pending = crate::task_notice::Pending::new(&parent, "t-1", 2, 10);
        {
            let beta = v.agents.get_mut("beta/a").unwrap();
            beta.run_id = Some([7; 16]);
            beta.running = false;
            beta.exit_code = Some(0);
        }
        assert!(!pending.ready(&v), "stopped, no word");
        v.agents.get_mut("beta/a").unwrap().mesh_reach = agora_mesh::broker::REACH_RESUME.into();
        assert!(pending.ready(&v), "dormant for its run");
        {
            let beta = v.agents.get_mut("beta/a").unwrap();
            beta.mesh_reach = String::new();
            beta.paused = Some(crate::projection::pauses::PausedView {
                at_ms: 1,
                pause_id: "p-1".into(),
                code: String::new(),
            });
        }
        assert!(pending.ready(&v), "paused: its node keeps its mail too");
        v.agents.get_mut("beta/a").unwrap().run_id = Some([8; 16]);
        assert!(!pending.ready(&v), "another run");
    }

    #[test]
    fn the_board_stays_in_use_after_a_node_drops_while_it_holds_unfinished_work() {
        // ADR-0039 amendment A. `alpha` and `beta` share the project and `alpha` makes a task; `beta` goes offline.
        let b = Boards::new();
        let both = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &both,
            "alpha",
            "task_create",
            json!({"title": "t", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let first = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let alone = view(&["alpha"]);
        // Still the hub's board: the task is listed, a new one gets a new id, a handoff to the offline node says so.
        let listed = run(&b, &alone, "alpha", "task_list", json!({}), 2);
        assert!(
            matches!(listed.verdict, Verdict::Done { .. }),
            "{:?}",
            listed.verdict
        );
        let again = run(
            &b,
            &alone,
            "alpha",
            "task_create",
            json!({"title": "u", "depends_on": []}),
            3,
        );
        let Verdict::Done { result, .. } = again.verdict else {
            panic!("{:?}", again.verdict)
        };
        let second = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(first, second);
        run(
            &b,
            &alone,
            "alpha",
            "task_claim",
            json!({"task_id": first}),
            4,
        );
        let h = run(
            &b,
            &alone,
            "alpha",
            "handoff",
            json!({"to": "beta/a", "task_id": first, "summary": "s", "refs": []}),
            5,
        );
        assert_eq!(code(&h), "node.offline");
        // Everything done and no lease: one node alone goes back to its local broker.
        run(
            &b,
            &alone,
            "alpha",
            "task_complete",
            json!({"task_id": first, "summary": "d"}),
            6,
        );
        run(
            &b,
            &alone,
            "alpha",
            "task_claim",
            json!({"task_id": second}),
            7,
        );
        run(
            &b,
            &alone,
            "alpha",
            "task_complete",
            json!({"task_id": second, "summary": "d"}),
            8,
        );
        assert_eq!(
            run(&b, &alone, "alpha", "task_list", json!({}), 9).verdict,
            Verdict::NotShared
        );
    }

    #[test]
    fn a_lease_ends_at_its_ttl_even_if_nobody_releases_it() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let args = json!({"paths": ["x"], "ttl_s": 10});
        assert_ne!(
            code(&run(&b, &v, "alpha", "lease_acquire", args.clone(), 1_000)),
            "lease.held"
        );
        assert_eq!(
            code(&run(&b, &v, "beta", "lease_acquire", args.clone(), 5_000)),
            "lease.held"
        );
        let a = run(&b, &v, "beta", "lease_acquire", args, 12_000);
        assert_eq!(code(&a), "");
        assert!(a.events.iter().any(|e| matches!(e, Body::LeaseReleased(_))));
    }

    #[test]
    fn an_agent_that_ended_gives_its_task_back() {
        let b = Boards::new();
        let mut v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "t", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": id}), 2);
        v.agents.get_mut("alpha/a").unwrap().running = false;
        let a = run(&b, &v, "beta", "task_claim", json!({"task_id": id}), 3);
        assert_eq!(code(&a), "");
    }

    #[test]
    fn a_restarted_node_does_not_inherit_the_claims_of_its_dead_agents() {
        // After a crash the node starts again and its first agent is `a` again: the claim of the one that died must not carry over.
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "t", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": id}), 2);
        assert_eq!(
            code(&run(
                &b,
                &v,
                "beta",
                "task_claim",
                json!({"task_id": id}),
                3
            )),
            "task.not_open"
        );
        let released = b.node_restarted("alpha", 4);
        assert_eq!(released.len(), 1);
        assert!(!released[0].1.is_empty());
        // `alpha/a` runs again in the view (the new agent), yet the task is open for anyone.
        assert_eq!(
            code(&run(
                &b,
                &v,
                "beta",
                "task_claim",
                json!({"task_id": id}),
                5
            )),
            ""
        );
        // A node that has no agent on any board changes nothing.
        assert!(b.node_restarted("delta", 6).is_empty());
    }

    #[test]
    fn a_handoff_to_an_offline_node_changes_nothing() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "t", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": id}), 2);
        // gamma has a checkout and an agent but is offline.
        let a = run(
            &b,
            &v,
            "alpha",
            "handoff",
            json!({"to": "gamma/a", "task_id": id, "summary": "s", "refs": []}),
            3,
        );
        assert_eq!(code(&a), "node.offline");
        assert!(a.handoff.is_none());
        // Still alpha's: beta cannot take it.
        assert_eq!(
            code(&run(
                &b,
                &v,
                "beta",
                "task_claim",
                json!({"task_id": id}),
                4
            )),
            "task.not_open"
        );
    }

    /// A board merged from parts stored through different positions is checked from the earliest: a run that began after the part
    /// holding its lease was stored inherits nothing, whichever part comes first, and a part with no position does not turn it off.
    #[test]
    fn a_merged_board_is_checked_from_its_earliest_parts_position() {
        let lease = json!({"paths": ["README.md"], "ttl_s": 600});
        let mut v = view(&["alpha", "beta"]);
        let held = Boards::new();
        assert_eq!(
            code(&run(&held, &v, "alpha", "lease_acquire", lease.clone(), 2)),
            ""
        );
        let later = held.snapshot_through("p", 3, 10).unwrap();
        let other = Boards::new();
        run(
            &other,
            &v,
            "beta",
            "task_create",
            json!({"title": "t", "detail": "d", "depends_on": []}),
            2,
        );
        let first = other.snapshot_through("p", 3, 20).unwrap();
        let unpositioned = other.snapshot("p", 3).unwrap();
        let merged = |parts: &[Vec<u8>]| {
            let b = Boards::new();
            let m = b.merge_snapshots(parts, 3, |_| true);
            b.load("p", &m.bytes, 3);
            b
        };
        // Begun between the two positions, after the lease's part was stored: a new run.
        v.agents.get_mut("alpha/a").unwrap().run_since = 15;
        let b = merged(&[first.clone(), later.clone()]);
        assert_eq!(
            code(&run(&b, &v, "beta", "lease_acquire", lease.clone(), 4)),
            ""
        );
        let b = merged(&[unpositioned, later.clone()]);
        assert_eq!(
            code(&run(&b, &v, "beta", "lease_acquire", lease.clone(), 4)),
            ""
        );
        // Begun before both: the run that held it keeps it.
        v.agents.get_mut("alpha/a").unwrap().run_since = 5;
        let b = merged(&[first, later]);
        assert_eq!(
            code(&run(&b, &v, "beta", "lease_acquire", lease, 4)),
            "lease.held"
        );
    }

    /// Follow-ups, "Merged boards and the stored position": each holder is checked from the position of the part that held its work,
    /// not from the earliest part's. A run that began after another part was stored, but before its own part was, keeps its lease (the
    /// false positive the earliest position gave).
    #[test]
    fn a_merged_board_checks_each_holder_from_its_own_parts_position() {
        let lease = json!({"paths": ["README.md"], "ttl_s": 600});
        let mut v = view(&["alpha", "beta"]);
        let held = Boards::new();
        assert_eq!(
            code(&run(&held, &v, "alpha", "lease_acquire", lease.clone(), 2)),
            ""
        );
        let lease_part = held.snapshot_through("p", 3, 20).unwrap();
        let other = Boards::new();
        run(
            &other,
            &v,
            "beta",
            "task_create",
            json!({"title": "t", "detail": "d", "depends_on": []}),
            2,
        );
        let early_part = other.snapshot_through("p", 3, 10).unwrap();
        // Begun after the early part was stored, before the lease's own part was: the run that held the lease.
        v.agents.get_mut("alpha/a").unwrap().run_since = 15;
        for parts in [
            [early_part.clone(), lease_part.clone()],
            [lease_part.clone(), early_part.clone()],
        ] {
            let b = Boards::new();
            let m = b.merge_snapshots(&parts, 3, |_| true);
            b.load("p", &m.bytes, 3);
            assert_eq!(
                code(&run(&b, &v, "beta", "lease_acquire", lease.clone(), 4)),
                "lease.held"
            );
        }
        // Stored again before its first sync (a store at a later position): each holder keeps its own part's position, never the later
        // one, and the next restore judges the same way.
        let b = Boards::new();
        let m = b.merge_snapshots(&[early_part, lease_part], 3, |_| true);
        b.load("p", &m.bytes, 3);
        let again = b.snapshot_through("p", 3, 1000).unwrap();
        let stored: Value = serde_json::from_slice(&again).unwrap();
        assert_eq!(stored["through"], 10);
        assert_eq!(stored["positions"]["alpha/a"], 20);
        let b = Boards::new();
        b.load("p", &again, 3);
        assert_eq!(
            code(&run(&b, &v, "beta", "lease_acquire", lease.clone(), 4)),
            "lease.held"
        );
        // A run begun after its own part was stored is a new run all the same.
        v.agents.get_mut("alpha/a").unwrap().run_since = 25;
        let b = Boards::new();
        b.load("p", &again, 3);
        assert_eq!(code(&run(&b, &v, "beta", "lease_acquire", lease, 4)), "");
    }

    /// The other half: a holder whose part has no position (an older hub) is never judged by another part's position, which could be
    /// later than its own: a run that may have begun after its part was stored inherits nothing (it gives the work back, as when it
    /// ends; the safe way, since the part's own time is not known).
    #[test]
    fn a_merged_board_never_lends_a_position_to_a_part_without_one() {
        let lease = json!({"paths": ["README.md"], "ttl_s": 600});
        let mut v = view(&["alpha", "beta"]);
        let held = Boards::new();
        assert_eq!(
            code(&run(&held, &v, "alpha", "lease_acquire", lease.clone(), 2)),
            ""
        );
        let unpositioned_lease = held.snapshot("p", 3).unwrap();
        let other = Boards::new();
        run(
            &other,
            &v,
            "beta",
            "task_create",
            json!({"title": "t", "detail": "d", "depends_on": []}),
            2,
        );
        let positioned = other.snapshot_through("p", 3, 20).unwrap();
        v.agents.get_mut("alpha/a").unwrap().run_since = 15;
        let b = Boards::new();
        let m = b.merge_snapshots(&[positioned, unpositioned_lease], 3, |_| true);
        b.load("p", &m.bytes, 3);
        assert_eq!(code(&run(&b, &v, "beta", "lease_acquire", lease, 4)), "");
    }

    /// Review of the board's run tracking (2026-11-29): a board restored after a hub restart registers its lease holders with no run.
    /// At its first sync, a holder whose run began after the stored position is a new run that took the id: the old run's lease and
    /// claim go; one whose run began before it keeps them.
    #[test]
    fn a_restored_boards_first_sync_frees_the_work_of_a_run_that_began_after_it_was_stored() {
        let b = Boards::new();
        let mut v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "t", "detail": "d", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": id}), 2);
        let lease = json!({"paths": ["README.md"], "ttl_s": 600});
        assert_eq!(
            code(&run(&b, &v, "alpha", "lease_acquire", lease.clone(), 2)),
            ""
        );
        let saved = b.snapshot_through("p", 3, 10).unwrap();

        // Kept run: it began before the board was stored.
        v.agents.get_mut("alpha/a").unwrap().run_since = 10;
        let kept = Boards::new();
        kept.load("p", &saved, 3);
        assert_eq!(
            code(&run(&kept, &v, "beta", "lease_acquire", lease.clone(), 4)),
            "lease.held"
        );
        assert_eq!(
            code(&run(
                &kept,
                &v,
                "beta",
                "task_claim",
                json!({"task_id": id}),
                4
            )),
            "task.not_open"
        );

        // A new run under the same id, begun after the board was stored: it inherits nothing.
        v.agents.get_mut("alpha/a").unwrap().run_since = 11;
        let fresh = Boards::new();
        fresh.load("p", &saved, 3);
        assert_eq!(
            code(&run(&fresh, &v, "beta", "lease_acquire", lease.clone(), 4)),
            ""
        );
        assert_eq!(
            code(&run(
                &fresh,
                &v,
                "beta",
                "task_claim",
                json!({"task_id": id}),
                4
            )),
            ""
        );

        // Stored again before its first sync (a merge, a reconcile): the older position is kept, so a later restore still checks.
        let stored = Boards::new();
        stored.load("p", &saved, 3);
        let restored: Value =
            serde_json::from_slice(&stored.snapshot_through("p", 3, 99).unwrap()).unwrap();
        assert_eq!(restored["through"], 10);
        run(&stored, &v, "beta", "task_list", json!({}), 4);
        let synced: Value =
            serde_json::from_slice(&stored.snapshot_through("p", 4, 99).unwrap()).unwrap();
        assert_eq!(synced["through"], 99);

        // A call rolled back to before the first sync gets the check again.
        let again = Boards::new();
        again.load("p", &saved, 3);
        let before = again.checkpoint("p");
        run(&again, &v, "beta", "task_list", json!({}), 4);
        again.restore("p", before);
        assert_eq!(
            code(&run(&again, &v, "beta", "lease_acquire", lease, 4)),
            ""
        );
    }

    #[test]
    fn tasks_survive_a_restart_and_a_claim_by_an_agent_that_is_gone_is_given_back() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "keep me", "detail": "d", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": id}), 2);
        let saved = b.snapshot("p", 3).unwrap();

        // A new hub process: same view, empty memory, then the stored board.
        let b2 = Boards::new();
        b2.load("p", &saved, 3);
        let a = run(&b2, &v, "beta", "task_list", json!({}), 3);
        let Verdict::Done { result, .. } = a.verdict else {
            panic!()
        };
        let list = agora_mesh::mcp::tool_result_value(&result).unwrap();
        assert_eq!(
            (list[0]["title"].as_str(), list[0]["owner"].as_str()),
            (Some("keep me"), Some("alpha/a"))
        );
        // New ids do not collide with restored ones.
        let n = run(
            &b2,
            &v,
            "beta",
            "task_create",
            json!({"title": "new", "depends_on": []}),
            4,
        );
        let Verdict::Done { result, .. } = n.verdict else {
            panic!()
        };
        assert_ne!(
            agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
                .as_str()
                .unwrap(),
            id
        );

        // The owner is no longer running after the restart: its claim is given back.
        let b3 = Boards::new();
        b3.load("p", &saved, 5);
        let mut gone = view(&["alpha", "beta"]);
        gone.agents.remove("alpha/a");
        assert_eq!(
            code(&run(
                &b3,
                &gone,
                "beta",
                "task_claim",
                json!({"task_id": id}),
                5
            )),
            ""
        );

        // Garbage in the store never takes the hub down.
        Boards::new().load("p", b"not json", 1);
    }

    #[test]
    fn an_unexpired_lease_survives_a_restart_and_an_expired_one_does_not() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["keep"], "ttl_s": 100}),
            1_000,
        );
        run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["gone"], "ttl_s": 5}),
            1_000,
        );
        let saved = b.snapshot("p", 2_000).unwrap();
        let b2 = Boards::new();
        // The hub is back at t = 10 s: "gone" ended at 6 s, "keep" lasts until 101 s.
        b2.load("p", &saved, 10_000);
        assert_eq!(
            code(&run(
                &b2,
                &v,
                "beta",
                "lease_acquire",
                json!({"paths": ["keep"], "ttl_s": 10}),
                10_001
            )),
            "lease.held"
        );
        assert_eq!(
            code(&run(
                &b2,
                &v,
                "beta",
                "lease_acquire",
                json!({"paths": ["gone"], "ttl_s": 10}),
                10_001
            )),
            ""
        );
    }

    #[test]
    fn a_restored_lease_is_freed_when_its_holder_ends() {
        // A lease restored from the store belongs to a grant again: its holder's end frees it, as it frees a live one.
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let args = json!({"paths": ["src/x.rs"], "ttl_s": 3600});
        run(&b, &v, "alpha", "lease_acquire", args.clone(), 1_000);
        let saved = b.snapshot("p", 1_000).unwrap();
        let mut gone = v.clone();
        gone.agents.get_mut("alpha/a").unwrap().running = false;
        for seen_running_first in [true, false] {
            let b2 = Boards::new();
            b2.load("p", &saved, 2_000);
            if seen_running_first {
                let held = run(&b2, &v, "beta", "lease_acquire", args.clone(), 2_100);
                assert_eq!(code(&held), "lease.held");
                assert!(!held
                    .events
                    .iter()
                    .any(|e| matches!(e, Body::LeaseGranted(_))));
            }
            let a = run(&b2, &gone, "beta", "lease_acquire", args.clone(), 3_000);
            assert_eq!(code(&a), "", "seen_running_first={seen_running_first}");
            assert!(a
                .events
                .iter()
                .any(|e| matches!(e, Body::LeaseReleased(l) if l.agent_id == "alpha/a")));
        }
    }

    #[test]
    fn a_board_restored_after_its_node_restarted_does_not_hand_dead_agents_work_to_reused_ids() {
        // The hub reopens, alpha's process starts again (its first agent is `a` again), and only then is the board restored.
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let mut ids = Vec::new();
        for node in ["alpha", "beta"] {
            let made = run(&b, &v, node, "task_create", json!({"title": node}), 1);
            let Verdict::Done { result, .. } = made.verdict else {
                panic!()
            };
            let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
                .as_str()
                .unwrap()
                .to_string();
            run(&b, &v, node, "task_claim", json!({"task_id": id}), 2);
            ids.push(id);
        }
        run(
            &b,
            &v,
            "alpha",
            "lease_acquire",
            json!({"paths": ["src"], "ttl_s": 3600}),
            3,
        );
        let saved = b.snapshot("p", 3).unwrap();
        let b2 = Boards::new();
        assert!(b2.node_restarted("alpha", 10).is_empty());
        b2.load("p", &saved, 20);
        // The new alpha/a does not own the dead one's task; it is open, and its path is free.
        assert_eq!(
            code(&run(
                &b2,
                &v,
                "alpha",
                "task_complete",
                json!({"task_id": ids[0], "summary": "x"}),
                30
            )),
            "task.not_owner"
        );
        assert_eq!(
            code(&run(
                &b2,
                &v,
                "beta",
                "task_claim",
                json!({"task_id": ids[0]}),
                31
            )),
            "",
        );
        assert_eq!(
            code(&run(
                &b2,
                &v,
                "beta",
                "lease_acquire",
                json!({"paths": ["src/x.rs"], "ttl_s": 60}),
                32
            )),
            ""
        );
        // beta did not restart: its claim stays.
        assert_eq!(
            code(&run(
                &b2,
                &v,
                "alpha",
                "task_claim",
                json!({"task_id": ids[1]}),
                33
            )),
            "task.not_open"
        );
    }

    #[test]
    fn a_handoff_that_could_not_be_delivered_is_undone() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "t", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": id}), 2);
        let a = run(
            &b,
            &v,
            "alpha",
            "handoff",
            json!({"to": "beta/a", "task_id": id, "summary": "s", "refs": []}),
            3,
        );
        let h = a.handoff.unwrap();
        assert_eq!(
            code(&run(
                &b,
                &v,
                "alpha",
                "task_complete",
                json!({"task_id": id, "summary": "x"}),
                4
            )),
            "task.not_owner"
        );
        let events = b.revert_handoff(&h);
        assert!(!events.is_empty());
        // Back with the giver, who can finish it; the receiver cannot.
        assert_eq!(
            code(&run(
                &b,
                &v,
                "beta",
                "task_complete",
                json!({"task_id": id, "summary": "x"}),
                5
            )),
            "task.not_owner"
        );
        assert_eq!(
            code(&run(
                &b,
                &v,
                "alpha",
                "task_complete",
                json!({"task_id": id, "summary": "x"}),
                6
            )),
            ""
        );
    }

    /// Every machine of `v`, as if each one's link agreed on the hub-wide view.
    fn every(v: &View) -> BTreeSet<String> {
        v.nodes.keys().cloned().collect()
    }

    /// ADR-0112 Amendment A: a machine whose link did not agree on `mesh.fleet_status.v1` (policy `mesh.fleet = false`, or an older
    /// node) is left out with its agents, whether it is online or not.
    #[test]
    fn fleet_status_leaves_out_machines_that_did_not_agree() {
        let v = view(&["alpha", "beta", "gamma"]);
        let agreed: BTreeSet<String> = ["alpha", "gamma"].iter().map(|s| s.to_string()).collect();
        let f = fleet(&v, &agreed);
        let ids = |key: &str, field: &str| -> Vec<String> {
            f[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r[field].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(ids("machines", "id"), ["alpha", "gamma"]);
        assert_eq!(ids("agents", "agent_id"), ["alpha/a", "gamma/a"]);
        assert!(!f.to_string().contains("beta"), "{f}");
        let none = fleet(&v, &BTreeSet::new());
        assert_eq!(
            none,
            json!({"machines": [], "agents": [], "partial": false})
        );
    }

    /// ADR-0112: `fleet_status` lists every machine the hub knows (offline ones too) and every running agent on an online machine,
    /// in every project, with exactly the agreed fields: nothing an agent wrote, no task, label, `doing`, message or file name.
    #[test]
    fn fleet_status_lists_every_machine_and_running_agent_with_only_the_agreed_fields() {
        let mut v = view(&["alpha", "beta"]);
        v.nodes.get_mut("alpha").unwrap().os = "linux".into();
        v.nodes.get_mut("alpha").unwrap().build = "0.3.40".into();
        v.nodes.get_mut("alpha").unwrap().last_event_ms = 77;
        let beta = v.agents.get_mut("beta/a").unwrap();
        beta.project_id = "other".into();
        beta.state = AgentState::Working;
        beta.parent_agent_id = "beta/boss".into();
        beta.worktree_id = "w1".into();
        v.worktrees.insert(
            "w1".into(),
            crate::projection::WorktreeView {
                checkout_id: String::new(),
                path: "/home/me/other".into(),
                branch: String::new(),
                files_changed: 0,
                insertions: 0,
                deletions: 0,
                head_commit: String::new(),
            },
        );
        // A machine the owner forgot, and an agent that ended: neither is listed.
        v.nodes.get_mut("gamma").unwrap().forgotten = true;
        let mut ended = v.agents["alpha/a"].clone();
        ended.running = false;
        v.agents.insert("alpha/old".into(), ended);
        // Board work that names a task: never in the answer.
        let b = Boards::new();
        run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "SECRET-TITLE"}),
            1,
        );

        let f = fleet(&v, &every(&v));
        let machines = f["machines"].as_array().unwrap();
        let ids: Vec<&str> = machines.iter().map(|m| m["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["alpha", "beta"], "{f}");
        assert_eq!(
            machines[0],
            json!({"id": "alpha", "online": true, "os": "linux", "build": "0.3.40", "agents_running": 1, "last_seen_ms": 77})
        );
        let agents = f["agents"].as_array().unwrap();
        let ids: Vec<&str> = agents
            .iter()
            .map(|a| a["agent_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["alpha/a", "beta/a"], "{f}");
        assert_eq!(
            agents[1],
            json!({"agent_id": "beta/a", "kind": "shell", "machine": "beta", "project": "other", "state": "working",
                   "workspace": "/home/me/other", "parent": "beta/boss"})
        );
        for a in agents {
            let mut keys: Vec<&str> = a.as_object().unwrap().keys().map(String::as_str).collect();
            keys.sort_unstable();
            assert_eq!(
                keys,
                [
                    "agent_id",
                    "kind",
                    "machine",
                    "parent",
                    "project",
                    "state",
                    "workspace"
                ]
            );
        }
        assert_eq!(f["partial"], false);
        let text = f.to_string();
        for absent in ["SECRET-TITLE", "doing", "label", "task", "gamma"] {
            assert!(!text.contains(absent), "{absent} in {text}");
        }
        // An agent on an offline machine is not listed; the machine still is.
        let v = view(&["alpha"]);
        let f = fleet(&v, &every(&v));
        assert_eq!(f["machines"].as_array().unwrap().len(), 3);
        assert_eq!(f["agents"].as_array().unwrap().len(), 1);
    }

    /// ADR-0112: at most 64 machines and 200 agents; a cut list says `partial: true`.
    #[test]
    fn fleet_status_is_cut_at_its_caps_and_says_so() {
        let mut v = view(&["alpha"]);
        let template = v.agents["alpha/a"].clone();
        for i in 0..FLEET_MAX_AGENTS {
            v.agents.insert(format!("alpha/x{i:03}"), template.clone());
        }
        let f = fleet(&v, &every(&v));
        assert_eq!(f["agents"].as_array().unwrap().len(), FLEET_MAX_AGENTS);
        assert_eq!(f["partial"], true);
        // Exactly at the cap is whole.
        v.agents.remove("alpha/a");
        assert_eq!(fleet(&v, &every(&v))["partial"], false);

        let mut v = view(&["alpha"]);
        let node = v.nodes["alpha"].clone();
        for i in 0..FLEET_MAX_MACHINES {
            v.nodes.insert(format!("m{i:03}"), node.clone());
        }
        let f = fleet(&v, &every(&v));
        assert_eq!(f["machines"].as_array().unwrap().len(), FLEET_MAX_MACHINES);
        assert_eq!(f["partial"], true);
    }

    /// F4 of the #1205 review: the hub cleans what nodes reported (control characters, bidi and other invisible marks) and keeps a
    /// full answer well inside its limit for a board result; a byte budget that is reached cuts the answer and says `partial: true`.
    #[test]
    fn fleet_status_text_is_cleaned_and_the_answer_stays_under_the_board_limit() {
        let mut v = view(&["alpha"]);
        let dirty = |n: usize| "a\u{1b}[31m\"\\\u{202e}\u{200b}\n\t".repeat(n).to_string();
        for node in v.nodes.values_mut() {
            node.os = dirty(50);
            node.build = dirty(50);
        }
        let template = v.agents["alpha/a"].clone();
        for i in 0..FLEET_MAX_AGENTS {
            let mut a = template.clone();
            a.kind = dirty(200);
            a.project_id = dirty(200);
            a.parent_agent_id = dirty(200);
            a.worktree_id = "w".into();
            v.agents.insert(format!("alpha/x{i:03}{}", dirty(30)), a);
        }
        v.worktrees.insert(
            "w".into(),
            crate::projection::WorktreeView {
                checkout_id: String::new(),
                path: dirty(500),
                branch: String::new(),
                files_changed: 0,
                insertions: 0,
                deletions: 0,
                head_commit: String::new(),
            },
        );
        let a = fleet_answer(&v, &every(&v));
        let Verdict::Done { result, .. } = &a.verdict else {
            panic!()
        };
        let wire = result.to_string();
        assert!(
            wire.len() < crate::server::MAX_BOARD_RESULT,
            "{}",
            wire.len()
        );
        let text = result["content"][0]["text"].as_str().unwrap();
        let f: Value = serde_json::from_str(text).unwrap();
        assert_eq!(f["agents"].as_array().unwrap().len(), FLEET_MAX_AGENTS);
        // Every text value, not the serialized answer (which escapes control characters anyway).
        fn texts(v: &Value, out: &mut Vec<String>) {
            match v {
                Value::String(s) => out.push(s.clone()),
                Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
                Value::Object(o) => o.values().for_each(|x| texts(x, out)),
                _ => {}
            }
        }
        let mut all = Vec::new();
        texts(&f, &mut all);
        assert!(all.len() > 1000);
        for t in &all {
            assert!(
                !t.chars()
                    .any(|c| c.is_control() || agora_core::text::is_hidden(c)),
                "{t:?}"
            );
        }
        assert!(f["agents"][0]["kind"].as_str().unwrap().len() <= 64);
        assert!(f["agents"][0]["workspace"].as_str().unwrap().len() <= FLEET_PATH_MAX);

        // A small budget cuts the answer and says so.
        let cut = fleet_within(&v, &every(&v), 4096);
        assert_eq!(cut["partial"], true);
        assert!(
            cut.to_string().len() < 4096 + 64,
            "{}",
            cut.to_string().len()
        );
        assert!(cut["agents"].as_array().unwrap().len() < FLEET_MAX_AGENTS);
    }

    /// F1820: an agent started in a folder (a workspace the node registered, ADR-0052, as every helper is, ADR-0057) has no worktree;
    /// its folder is the workspace's. `fleet_status` and `workspace_status` give it as for an agent in a worktree, never empty.
    #[test]
    fn an_agent_in_a_folder_has_that_folder_in_the_hubs_answers() {
        use agora_protocol::v1::{self as v1, Event};
        let ev = |seq: u64, body: Body| Event {
            producer_id: "alpha".into(),
            seq,
            at_ms: seq,
            body: Some(body),
        };
        let mut v = View::default();
        v.apply(&ev(
            1,
            Body::NodeOnline(v1::NodeOnline {
                node_id: "alpha".into(),
                hostname: "alpha".into(),
                ..Default::default()
            }),
        ));
        v.apply(&ev(
            2,
            Body::WorktreeCreated(v1::WorktreeCreated {
                worktree_id: "w1".into(),
                checkout_id: "c1".into(),
                path: "/src/tree".into(),
                branch: "b".into(),
            }),
        ));
        v.apply(&ev(
            3,
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "tree".into(),
                project_id: "p".into(),
                node_id: "alpha".into(),
                worktree_id: "w1".into(),
                kind: "claude".into(),
                ..Default::default()
            }),
        ));
        // As the node records a start in a folder: the workspace, the binding, then the start without a worktree.
        v.apply(&ev(
            4,
            Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: "ws1".into(),
                node_id: "alpha".into(),
                project_id: "p".into(),
                path: "/home/me/folder".into(),
                ..Default::default()
            }),
        ));
        v.apply(&ev(
            5,
            Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                agent_id: "helper".into(),
                workspace_id: "ws1".into(),
            }),
        ));
        v.apply(&ev(
            6,
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "helper".into(),
                project_id: "p".into(),
                node_id: "alpha".into(),
                kind: "claude".into(),
                ..Default::default()
            }),
        ));
        let f = fleet(&v, &every(&v));
        let fleet_row = |id: &str| {
            f["agents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["agent_id"] == id)
                .cloned()
                .unwrap()
        };
        assert_eq!(fleet_row("alpha/tree")["workspace"], "/src/tree");
        assert_eq!(fleet_row("alpha/helper")["workspace"], "/home/me/folder");
        let Verdict::Done { result, .. } = Boards::new()
            .status(&v, "p", &AgentId::new("alpha/a"), 10)
            .verdict
        else {
            panic!("workspace_status is answered");
        };
        let st: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        let status_row = |id: &str| {
            st["agents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == id)
                .cloned()
                .unwrap()
        };
        assert_eq!(status_row("alpha/tree")["workspace"], "/src/tree");
        assert_eq!(status_row("alpha/helper")["workspace"], "/home/me/folder");
    }

    #[test]
    fn f397_a_failed_handoff_does_not_return_a_task_to_a_giver_that_ended() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "target", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": id}), 2);
        let handoff = run(
            &b,
            &v,
            "alpha",
            "handoff",
            json!({"to": "beta/a", "task_id": id, "summary": "s", "refs": []}),
            3,
        )
        .handoff
        .unwrap();
        let mut gone = v.clone();
        gone.agents.get_mut("alpha/a").unwrap().running = false;
        run(&b, &gone, "beta", "task_list", json!({}), 4);
        println!("CONTROL OK");

        b.revert_handoff(&handoff);
        let saved: Value = serde_json::from_slice(&b.snapshot("p", 5).unwrap()).unwrap();
        let actual = saved["tasks"][0]["owner"].as_str();
        println!("EXPECTED: None");
        println!("ACTUAL: {actual:?}");
        if actual.is_none() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, None);
    }

    #[test]
    fn f398_a_failed_handoff_returns_an_open_task_when_only_the_receiver_ended() {
        let b = Boards::new();
        let v = view(&["alpha", "beta"]);
        let made = run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "target", "depends_on": []}),
            1,
        );
        let Verdict::Done { result, .. } = made.verdict else {
            panic!()
        };
        let id = agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        run(&b, &v, "alpha", "task_claim", json!({"task_id": id}), 2);
        let handoff = run(
            &b,
            &v,
            "alpha",
            "handoff",
            json!({"to": "beta/a", "task_id": id, "summary": "s", "refs": []}),
            3,
        )
        .handoff
        .unwrap();
        let mut gone = v.clone();
        gone.agents.get_mut("beta/a").unwrap().running = false;
        run(&b, &gone, "alpha", "task_list", json!({}), 4);
        let before: Value = serde_json::from_slice(&b.snapshot("p", 4).unwrap()).unwrap();
        assert!(before["tasks"][0]["owner"].is_null());
        println!("CONTROL OK");

        b.revert_handoff(&handoff);
        let saved: Value = serde_json::from_slice(&b.snapshot("p", 5).unwrap()).unwrap();
        let actual = saved["tasks"][0]["owner"].as_str();
        println!("EXPECTED: Some(\"alpha/a\")");
        println!("ACTUAL: {actual:?}");
        if actual == Some("alpha/a") {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, Some("alpha/a"));
    }

    #[test]
    fn f399_a_snapshot_whose_next_id_collides_with_a_task_is_ignored() {
        let correct = Boards::new();
        let snapshot = json!({
            "next": 2,
            "tasks": [{"id": "t-1", "title": "kept", "detail": "", "depends_on": [],
                       "done": false, "owner": null, "summary": null}],
            "leases": []
        });
        correct.load("p", snapshot.to_string().as_bytes(), 0);
        let listed = run(
            &correct,
            &view(&["alpha", "beta"]),
            "alpha",
            "task_list",
            json!({}),
            1,
        );
        let list: Value = serde_json::from_str(&text(&listed)).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1);
        println!("CONTROL OK");

        let damaged = Boards::new();
        let snapshot = json!({
            "next": 1,
            "tasks": [{"id": "t-1", "title": "must not load", "detail": "", "depends_on": [],
                       "done": false, "owner": null, "summary": null}],
            "leases": []
        });
        damaged.load("p", snapshot.to_string().as_bytes(), 0);
        let listed = run(
            &damaged,
            &view(&["alpha", "beta"]),
            "alpha",
            "task_list",
            json!({}),
            1,
        );
        let actual: Value = serde_json::from_str(&text(&listed)).unwrap();
        println!("EXPECTED: []");
        println!("ACTUAL: {actual}");
        if actual.as_array().is_some_and(Vec::is_empty) {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, json!([]));
    }

    #[test]
    fn verifies_f397_failed_handoff_giver_liveness_boundaries() {
        let (normal, _, id, handoff) = handed_off_task();
        normal.revert_handoff(&handoff);
        let snapshot: Value = serde_json::from_slice(&normal.snapshot("p", 4).unwrap()).unwrap();
        assert_eq!(saved_task(&snapshot, &id)["owner"], "alpha/a");

        let (giver_gone, mut view, id, handoff) = handed_off_task();
        view.agents.get_mut("alpha/a").unwrap().running = false;
        run(&giver_gone, &view, "beta", "task_list", json!({}), 4);
        giver_gone.revert_handoff(&handoff);
        let snapshot: Value =
            serde_json::from_slice(&giver_gone.snapshot("p", 5).unwrap()).unwrap();
        assert!(saved_task(&snapshot, &id)["owner"].is_null());

        let (both_gone, mut view, id, handoff) = handed_off_task();
        view.agents.get_mut("alpha/a").unwrap().running = false;
        view.agents.get_mut("beta/a").unwrap().running = false;
        run(&both_gone, &view, "gamma", "task_list", json!({}), 4);
        both_gone.revert_handoff(&handoff);
        let snapshot: Value = serde_json::from_slice(&both_gone.snapshot("p", 5).unwrap()).unwrap();
        assert!(saved_task(&snapshot, &id)["owner"].is_null());
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f398_failed_handoff_receiver_race_boundaries() {
        let (receiver_gone, mut view, id, handoff) = handed_off_task();
        view.agents.get_mut("beta/a").unwrap().running = false;
        run(&receiver_gone, &view, "alpha", "task_list", json!({}), 4);
        receiver_gone.revert_handoff(&handoff);
        let snapshot: Value =
            serde_json::from_slice(&receiver_gone.snapshot("p", 5).unwrap()).unwrap();
        assert_eq!(saved_task(&snapshot, &id)["owner"], "alpha/a");

        // It came back under the same name and claimed the open task itself: that claim is not the hand-over's.
        let (came_back, mut view, id, handoff) = handed_off_task();
        view.agents.get_mut("beta/a").unwrap().running = false;
        run(&came_back, &view, "alpha", "task_list", json!({}), 4);
        view.agents.get_mut("beta/a").unwrap().running = true;
        run(
            &came_back,
            &view,
            "beta",
            "task_claim",
            json!({"task_id": id}),
            5,
        );
        came_back.revert_handoff(&handoff);
        let snapshot: Value = serde_json::from_slice(&came_back.snapshot("p", 6).unwrap()).unwrap();
        assert_eq!(saved_task(&snapshot, &id)["owner"], "beta/a");

        let (claimed_elsewhere, mut view, id, handoff) = handed_off_task();
        view.agents.get_mut("beta/a").unwrap().running = false;
        run(
            &claimed_elsewhere,
            &view,
            "gamma",
            "task_claim",
            json!({"task_id": id}),
            4,
        );
        claimed_elsewhere.revert_handoff(&handoff);
        let snapshot: Value =
            serde_json::from_slice(&claimed_elsewhere.snapshot("p", 5).unwrap()).unwrap();
        assert_eq!(saved_task(&snapshot, &id)["owner"], "gamma/a");

        let (completed, view, id, handoff) = handed_off_task();
        run(
            &completed,
            &view,
            "beta",
            "task_complete",
            json!({"task_id": id, "summary": "done"}),
            4,
        );
        completed.revert_handoff(&handoff);
        let snapshot: Value = serde_json::from_slice(&completed.snapshot("p", 5).unwrap()).unwrap();
        assert_eq!(saved_task(&snapshot, &id)["owner"], "beta/a");
        assert_eq!(saved_task(&snapshot, &id)["done"], true);
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f399_snapshot_task_id_boundaries() {
        let load = |snapshot: Value| {
            let boards = Boards::new();
            boards.load("p", snapshot.to_string().as_bytes(), 0);
            let listed = run(
                &boards,
                &view(&["alpha", "beta"]),
                "alpha",
                "task_list",
                json!({}),
                1,
            );
            serde_json::from_str::<Value>(&text(&listed)).unwrap()
        };
        let task = |id: &str| {
            json!({"id": id, "title": id, "detail": "", "depends_on": [],
                   "done": false, "owner": null, "summary": null})
        };

        assert_eq!(
            load(json!({"next": 3, "tasks": [task("t-1"), task("t-2")], "leases": []}))
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            load(json!({"next": 2, "tasks": [task("t-2")], "leases": []})),
            json!([])
        );
        assert_eq!(
            load(json!({"next": 2, "tasks": [task("t-1"), task("t-1")], "leases": []})),
            json!([])
        );
        assert_eq!(
            load(json!({"next": 2, "tasks": [task("other")], "leases": []})),
            json!([])
        );
        println!("FIX VERIFIED");
    }

    #[test]
    fn f400_a_snapshot_counter_at_u64_max_is_ignored_before_id_allocation_panics() {
        let valid = Boards::new();
        valid.load(
            "p",
            json!({"next": 1, "tasks": [], "leases": []})
                .to_string()
                .as_bytes(),
            0,
        );
        let control = run(
            &valid,
            &view(&["alpha", "beta"]),
            "alpha",
            "task_create",
            json!({"title": "control", "depends_on": []}),
            1,
        );
        assert_eq!(
            agora_mesh::mcp::tool_result_value(match &control.verdict {
                Verdict::Done { result, .. } => result,
                _ => panic!(),
            })
            .unwrap()["task_id"],
            "t-1"
        );
        println!("CONTROL OK");

        let damaged = Boards::new();
        damaged.load(
            "p",
            json!({"next": u64::MAX, "tasks": [], "leases": []})
                .to_string()
                .as_bytes(),
            0,
        );
        let actual = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(
                &damaged,
                &view(&["alpha", "beta"]),
                "alpha",
                "task_create",
                json!({"title": "target", "depends_on": []}),
                1,
            )
        }));
        println!("EXPECTED: Ok(t-1)");
        println!("ACTUAL: {}", if actual.is_ok() { "Ok" } else { "panic" });
        if actual.is_ok() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.is_ok());
    }

    #[test]
    fn f401_a_done_snapshot_task_without_an_owner_is_not_reopened() {
        let task = |owner: Value| {
            json!({"id": "t-1", "title": "task", "detail": "", "depends_on": [],
                   "done": true, "owner": owner, "summary": "done"})
        };
        let valid = Boards::new();
        valid.load(
            "p",
            json!({"next": 2, "tasks": [task(json!("alpha/a"))], "leases": []})
                .to_string()
                .as_bytes(),
            0,
        );
        let saved: Value = serde_json::from_slice(&valid.snapshot("p", 0).unwrap()).unwrap();
        assert_eq!(saved["tasks"][0]["done"], true);
        println!("CONTROL OK");

        // ADR-0163 Amendment A: a done task with no agent is a person's Mark done. It is restored done, with no agent, never reopened
        // (before the amendment such a board was refused instead).
        let marked = Boards::new();
        marked.load(
            "p",
            json!({"next": 2, "tasks": [task(Value::Null)], "leases": []})
                .to_string()
                .as_bytes(),
            0,
        );
        let tasks = marked.snapshot("p", 0).map_or(Value::Null, |bytes| {
            serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"].clone()
        });
        assert_eq!(tasks[0]["done"], true, "{tasks}");
        assert!(tasks[0]["owner"].is_null());
    }

    #[test]
    fn f402_a_snapshot_task_with_an_unknown_dependency_is_ignored() {
        let task = |dependency: &str| {
            json!({"id": "t-2", "title": "task", "detail": "", "depends_on": [dependency],
                   "done": false, "owner": null, "summary": null})
        };
        let valid = Boards::new();
        valid.load(
            "p",
            json!({
                "next": 3,
                "tasks": [
                    {"id": "t-1", "title": "dependency", "detail": "", "depends_on": [],
                     "done": true, "owner": "alpha/a", "summary": "done"},
                    task("t-1")
                ],
                "leases": []
            })
            .to_string()
            .as_bytes(),
            0,
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&valid.snapshot("p", 0).unwrap()).unwrap()["tasks"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        println!("CONTROL OK");

        let damaged = Boards::new();
        damaged.load(
            "p",
            // `t-3` is not below `next`: a later task would take that id. (An id below `next` that names no task is a merge's
            // waiting placeholder, ADR-0115, and loads.)
            json!({"next": 3, "tasks": [task("t-3")], "leases": []})
                .to_string()
                .as_bytes(),
            0,
        );
        let actual = damaged.snapshot("p", 0).map_or(0, |bytes| {
            serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"]
                .as_array()
                .unwrap()
                .len()
        });
        println!("EXPECTED: 0 tasks");
        println!("ACTUAL: {actual} tasks");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn f403_a_snapshot_with_a_dependency_cycle_is_ignored() {
        let task = |id: &str, dependency: &str| {
            json!({"id": id, "title": id, "detail": "", "depends_on": [dependency],
                   "done": false, "owner": null, "summary": null})
        };
        let valid = Boards::new();
        valid.load(
            "p",
            json!({
                "next": 3,
                "tasks": [
                    {"id": "t-1", "title": "first", "detail": "", "depends_on": [],
                     "done": false, "owner": null, "summary": null},
                    task("t-2", "t-1")
                ],
                "leases": []
            })
            .to_string()
            .as_bytes(),
            0,
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&valid.snapshot("p", 0).unwrap()).unwrap()["tasks"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        println!("CONTROL OK");

        let damaged = Boards::new();
        damaged.load(
            "p",
            json!({"next": 3, "tasks": [task("t-1", "t-2"), task("t-2", "t-1")], "leases": []})
                .to_string()
                .as_bytes(),
            0,
        );
        let actual = damaged.snapshot("p", 0).map_or(0, |bytes| {
            serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"]
                .as_array()
                .unwrap()
                .len()
        });
        println!("EXPECTED: 0 tasks");
        println!("ACTUAL: {actual} tasks");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn f404_a_snapshot_with_conflicting_live_leases_is_ignored_atomically() {
        let lease = |path: &str, holder: &str| json!({"path": path, "holder": holder, "expires_at_ms": 10_000});
        let valid = Boards::new();
        valid.load(
            "p",
            json!({
                "next": 1,
                "tasks": [],
                "leases": [lease("src/a", "alpha/a"), lease("src/b", "beta/a")]
            })
            .to_string()
            .as_bytes(),
            0,
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&valid.snapshot("p", 0).unwrap()).unwrap()["leases"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        println!("CONTROL OK");

        let damaged = Boards::new();
        damaged.load(
            "p",
            json!({
                "next": 1,
                "tasks": [],
                "leases": [lease("src", "alpha/a"), lease("src/lib", "beta/a")]
            })
            .to_string()
            .as_bytes(),
            0,
        );
        let actual = damaged.snapshot("p", 0).map_or(0, |bytes| {
            serde_json::from_slice::<Value>(&bytes).unwrap()["leases"]
                .as_array()
                .unwrap()
                .len()
        });
        println!("EXPECTED: 0 leases");
        println!("ACTUAL: {actual} leases");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn verifies_f400_snapshot_counter_allocation_boundaries() {
        let create_after = |next: u64| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({"next": next, "tasks": [], "leases": []})
                    .to_string()
                    .as_bytes(),
                0,
            );
            let answer = run(
                &boards,
                &view(&["alpha", "beta"]),
                "alpha",
                "task_create",
                json!({"title": "task", "depends_on": []}),
                1,
            );
            let Verdict::Done { result, .. } = answer.verdict else {
                panic!()
            };
            agora_mesh::mcp::tool_result_value(&result).unwrap()["task_id"]
                .as_str()
                .unwrap()
                .to_string()
        };

        assert_eq!(create_after(1), "t-1");
        assert_eq!(create_after(42), "t-42");
        assert_eq!(create_after(u64::MAX - 1), format!("t-{}", u64::MAX - 1));
        assert_eq!(create_after(0), "t-1");
        assert_eq!(create_after(u64::MAX), "t-1");
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f401_snapshot_task_terminal_state_boundaries() {
        let load = |done: bool, owner: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": "", "depends_on": [],
                               "done": done, "owner": owner, "summary": null}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards
                .snapshot("p", 0)
                .map(|bytes| serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"].clone())
        };

        let open = load(false, Value::Null).unwrap();
        assert_eq!(open[0]["done"], false);
        assert!(open[0]["owner"].is_null());
        let claimed = load(false, json!("alpha/a")).unwrap();
        assert_eq!(claimed[0]["done"], false);
        assert_eq!(claimed[0]["owner"], "alpha/a");
        let done = load(true, json!("alpha/a")).unwrap();
        assert_eq!(done[0]["done"], true);
        assert_eq!(done[0]["owner"], "alpha/a");
        // ADR-0163 Amendment A: a person's Mark done stays done and names no agent.
        let marked = load(true, Value::Null).unwrap();
        assert_eq!(marked[0]["done"], true);
        assert!(marked[0]["owner"].is_null());
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f402_snapshot_dependency_existence_boundaries() {
        let load = |tasks: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({"next": 4, "tasks": tasks, "leases": []})
                    .to_string()
                    .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).map_or(0, |bytes| {
                serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"]
                    .as_array()
                    .unwrap()
                    .len()
            })
        };
        let task = |id: &str, dependencies: Value| {
            json!({"id": id, "title": id, "detail": "", "depends_on": dependencies,
                   "done": false, "owner": null, "summary": null})
        };

        assert_eq!(load(json!([task("t-1", json!([]))])), 1);
        assert_eq!(
            load(json!([
                task("t-1", json!([])),
                task("t-2", json!(["t-1"])),
                task("t-3", json!(["t-1", "t-2"]))
            ])),
            3
        );
        // An id below `next` that no task has is a merge's waiting placeholder (ADR-0115): the task loads and keeps waiting.
        assert_eq!(load(json!([task("t-2", json!(["t-1"]))])), 1);
        assert_eq!(load(json!([task("t-1", json!(["t-9"]))])), 0);
        assert_eq!(load(json!([task("t-1", json!(["t-4"]))])), 0);
        assert_eq!(load(json!([task("t-1", json!(["x"]))])), 0);
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f403_snapshot_dependency_order_boundaries() {
        let load = |tasks: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({"next": 4, "tasks": tasks, "leases": []})
                    .to_string()
                    .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).is_some()
        };
        let task = |id: &str, dependencies: Value| {
            json!({"id": id, "title": id, "detail": "", "depends_on": dependencies,
                   "done": false, "owner": null, "summary": null})
        };

        assert!(load(json!([
            task("t-1", json!([])),
            task("t-2", json!(["t-1"])),
            task("t-3", json!(["t-2"]))
        ])));
        assert!(!load(json!([task("t-1", json!(["t-1"]))])));
        assert!(!load(json!([
            task("t-1", json!(["t-2"])),
            task("t-2", json!(["t-1"]))
        ])));
        // A merge (ADR-0115) can renumber a task above one that waits for it: no cycle, so it loads.
        assert!(load(json!([
            task("t-1", json!(["t-2"])),
            task("t-2", json!([]))
        ])));
        assert!(!load(json!([
            task("t-1", json!(["t-3"])),
            task("t-2", json!(["t-1"])),
            task("t-3", json!(["t-2"]))
        ])));
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f404_snapshot_lease_consistency_boundaries() {
        let load = |leases: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({"next": 1, "tasks": [], "leases": leases})
                    .to_string()
                    .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).map_or(0, |bytes| {
                serde_json::from_slice::<Value>(&bytes).unwrap()["leases"]
                    .as_array()
                    .unwrap()
                    .len()
            })
        };
        let lease = |path: &str, holder: &str| json!({"path": path, "holder": holder, "expires_at_ms": 10_000});

        assert_eq!(
            load(json!([lease("src/a", "alpha/a"), lease("src/b", "beta/a")])),
            2
        );
        assert_eq!(
            load(json!([
                lease("src", "alpha/a"),
                lease("src/lib", "alpha/a")
            ])),
            2
        );
        assert_eq!(
            load(json!([lease("src", "alpha/a"), lease("src/lib", "beta/a")])),
            0
        );
        assert_eq!(load(json!([lease("../outside", "alpha/a")])), 0);
        println!("FIX VERIFIED");
    }

    #[test]
    fn f405_a_non_array_dependency_field_does_not_silently_lose_dependencies() {
        let task = |id: &str, dependencies: Value| {
            json!({"id": id, "title": id, "detail": "", "depends_on": dependencies,
                   "done": false, "owner": null, "summary": null})
        };
        let load = |dependencies: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 3,
                    "tasks": [task("t-1", json!([])), task("t-2", dependencies)],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).map_or(0, |bytes| {
                serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"]
                    .as_array()
                    .unwrap()
                    .len()
            })
        };
        assert_eq!(load(json!(["t-1"])), 2);
        println!("CONTROL OK");

        let actual = load(json!("t-1"));
        println!("EXPECTED: 0 tasks");
        println!("ACTUAL: {actual} tasks");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn f406_a_non_boolean_done_field_does_not_reopen_a_completed_task() {
        let load = |done: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": "", "depends_on": [],
                               "done": done, "owner": "alpha/a", "summary": "done"}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards
                .snapshot("p", 0)
                .map(|bytes| serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"].clone())
        };
        assert_eq!(load(json!(true)).unwrap()[0]["done"], true);
        println!("CONTROL OK");

        let actual = load(json!("true"));
        println!("EXPECTED: None");
        println!("ACTUAL: {actual:?}");
        if actual.is_none() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.is_none());
    }

    #[test]
    fn f407_duplicate_snapshot_leases_are_not_partially_collapsed() {
        let lease =
            |path: &str| json!({"path": path, "holder": "alpha/a", "expires_at_ms": 10_000});
        let load = |leases: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({"next": 1, "tasks": [], "leases": leases})
                    .to_string()
                    .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).map_or(0, |bytes| {
                serde_json::from_slice::<Value>(&bytes).unwrap()["leases"]
                    .as_array()
                    .unwrap()
                    .len()
            })
        };
        assert_eq!(load(json!([lease("src/a"), lease("src/b")])), 2);
        println!("CONTROL OK");

        let actual = load(json!([lease("src/a"), lease("src/a")]));
        println!("EXPECTED: 0 leases");
        println!("ACTUAL: {actual} leases");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn f408_a_snapshot_task_owner_must_be_a_hub_qualified_agent() {
        let load = |owner: &str| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": "", "depends_on": [],
                               "done": false, "owner": owner, "summary": null}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).map_or(0, |bytes| {
                serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"]
                    .as_array()
                    .unwrap()
                    .len()
            })
        };
        assert_eq!(load("alpha/a"), 1);
        println!("CONTROL OK");

        let actual = load("alpha");
        println!("EXPECTED: 0 tasks");
        println!("ACTUAL: {actual} tasks");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn f409_a_snapshot_lease_holder_must_be_a_hub_qualified_agent() {
        let load = |holder: &str| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 1,
                    "tasks": [],
                    "leases": [{"path": "src", "holder": holder, "expires_at_ms": 10_000}]
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).map_or(0, |bytes| {
                serde_json::from_slice::<Value>(&bytes).unwrap()["leases"]
                    .as_array()
                    .unwrap()
                    .len()
            })
        };
        assert_eq!(load("alpha/a"), 1);
        println!("CONTROL OK");

        let actual = load("alpha");
        println!("EXPECTED: 0 leases");
        println!("ACTUAL: {actual} leases");
        if actual == 0 {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, 0);
    }

    #[test]
    fn verifies_f405_snapshot_dependency_field_type_boundaries() {
        let task = |id: &str, dependencies: Value| {
            json!({"id": id, "title": id, "detail": "", "depends_on": dependencies,
                   "done": false, "owner": null, "summary": null})
        };
        let load = |dependencies: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 3,
                    "tasks": [task("t-1", json!([])), task("t-2", dependencies)],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).is_some()
        };

        assert!(load(json!([])));
        assert!(load(json!(["t-1"])));
        assert!(!load(json!("t-1")));
        assert!(!load(Value::Null));
        assert!(!load(json!(["t-1", 2])));
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f406_snapshot_done_field_type_boundaries() {
        let load = |done: Value, owner: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": "", "depends_on": [],
                               "done": done, "owner": owner, "summary": null}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).is_some()
        };

        assert!(load(json!(false), Value::Null));
        assert!(load(json!(false), json!("alpha/a")));
        assert!(load(json!(true), json!("alpha/a")));
        assert!(!load(json!("false"), json!("alpha/a")));
        assert!(!load(json!(0), json!("alpha/a")));
        assert!(!load(Value::Null, json!("alpha/a")));
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f407_snapshot_duplicate_lease_boundaries() {
        let load = |paths: &[&str]| {
            let boards = Boards::new();
            let leases: Vec<Value> = paths
                .iter()
                .map(|path| json!({"path": path, "holder": "alpha/a", "expires_at_ms": 10_000}))
                .collect();
            boards.load(
                "p",
                json!({"next": 1, "tasks": [], "leases": leases})
                    .to_string()
                    .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).map_or(0, |bytes| {
                serde_json::from_slice::<Value>(&bytes).unwrap()["leases"]
                    .as_array()
                    .unwrap()
                    .len()
            })
        };

        assert_eq!(load(&["src/a"]), 1);
        assert_eq!(load(&["src/a", "src/b"]), 2);
        assert_eq!(load(&["src", "src/lib"]), 2);
        assert_eq!(load(&["src/a", "src/a"]), 0);
        assert_eq!(load(&["src/a", "./src/a"]), 0);
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f408_snapshot_task_owner_identity_boundaries() {
        let load = |owner: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": "", "depends_on": [],
                               "done": false, "owner": owner, "summary": null}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).is_some()
        };

        assert!(load(Value::Null));
        assert!(load(json!("alpha/a")));
        assert!(load(json!(BOARD_AGENT)));
        assert!(!load(json!("alpha")));
        assert!(!load(json!("/a")));
        assert!(!load(json!("alpha/")));
        assert!(!load(json!("alpha/a/extra")));
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f409_snapshot_lease_holder_identity_boundaries() {
        let load = |holder: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 1,
                    "tasks": [],
                    "leases": [{"path": "src", "holder": holder, "expires_at_ms": 10_000}]
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).is_some()
        };

        assert!(load(json!("alpha/a")));
        assert!(load(json!(BOARD_AGENT)));
        assert!(!load(json!("alpha")));
        assert!(!load(json!("/a")));
        assert!(!load(json!("alpha/")));
        assert!(!load(json!("alpha/a/extra")));
        assert!(!load(json!(7)));
        println!("FIX VERIFIED");
    }

    #[test]
    fn f410_a_non_string_snapshot_title_does_not_silently_become_empty() {
        let load = |title: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": title, "detail": "", "depends_on": [],
                               "done": false, "owner": null, "summary": null}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards
                .snapshot("p", 0)
                .map(|bytes| serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"].clone())
        };
        assert_eq!(load(json!("title")).unwrap()[0]["title"], "title");
        println!("CONTROL OK");

        let actual = load(json!(7));
        println!("EXPECTED: None");
        println!("ACTUAL: {actual:?}");
        if actual.is_none() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.is_none());
    }

    #[test]
    fn f411_a_non_string_snapshot_detail_does_not_silently_become_empty() {
        let load = |detail: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": detail, "depends_on": [],
                               "done": false, "owner": null, "summary": null}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards
                .snapshot("p", 0)
                .map(|bytes| serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"].clone())
        };
        assert_eq!(load(json!("detail")).unwrap()[0]["detail"], "detail");
        println!("CONTROL OK");

        let actual = load(json!(["detail"]));
        println!("EXPECTED: None");
        println!("ACTUAL: {actual:?}");
        if actual.is_none() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.is_none());
    }

    #[test]
    fn f412_a_non_string_snapshot_summary_does_not_silently_disappear() {
        let load = |summary: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": "", "depends_on": [],
                               "done": false, "owner": "alpha/a", "summary": summary}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards
                .snapshot("p", 0)
                .map(|bytes| serde_json::from_slice::<Value>(&bytes).unwrap()["tasks"].clone())
        };
        assert_eq!(load(json!("handoff")).unwrap()[0]["summary"], "handoff");
        println!("CONTROL OK");

        let actual = load(json!({"text": "handoff"}));
        println!("EXPECTED: None");
        println!("ACTUAL: {actual:?}");
        if actual.is_none() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.is_none());
    }

    #[test]
    fn f413_a_snapshot_with_no_id_counter_is_ignored() {
        let lease = json!({"path": "src", "holder": "alpha/a", "expires_at_ms": 10_000});
        let valid = Boards::new();
        valid.load(
            "p",
            json!({"next": 1, "tasks": [], "leases": [lease.clone()]})
                .to_string()
                .as_bytes(),
            0,
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&valid.snapshot("p", 0).unwrap()).unwrap()["leases"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        println!("CONTROL OK");

        let damaged = Boards::new();
        damaged.load(
            "p",
            json!({"tasks": [], "leases": [lease]})
                .to_string()
                .as_bytes(),
            0,
        );
        let actual = damaged.snapshot("p", 0);
        println!("EXPECTED: None");
        println!("ACTUAL: {}", if actual.is_some() { "Some" } else { "None" });
        if actual.is_none() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.is_none());
    }

    #[test]
    fn f414_restore_reserves_enough_id_space_for_every_live_lease() {
        let leases = json!([
            {"path": "src/a", "holder": "alpha/a", "expires_at_ms": 10_000},
            {"path": "src/b", "holder": "alpha/a", "expires_at_ms": 10_000}
        ]);
        let valid = Boards::new();
        valid.load(
            "p",
            json!({"next": u64::MAX - 3, "tasks": [], "leases": leases.clone()})
                .to_string()
                .as_bytes(),
            0,
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&valid.snapshot("p", 0).unwrap()).unwrap()["leases"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        println!("CONTROL OK");

        let damaged = Boards::new();
        let actual = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            damaged.load(
                "p",
                json!({"next": u64::MAX - 1, "tasks": [], "leases": leases})
                    .to_string()
                    .as_bytes(),
                0,
            );
        }));
        println!("EXPECTED: Ok and ignored");
        println!("ACTUAL: {}", if actual.is_ok() { "Ok" } else { "panic" });
        if actual.is_ok() && damaged.snapshot("p", 0).is_none() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.is_ok());
        assert!(damaged.snapshot("p", 0).is_none());
    }

    #[test]
    fn verifies_f410_snapshot_title_type_boundaries() {
        let load = |title: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": title, "detail": "", "depends_on": [],
                               "done": false, "owner": null, "summary": null}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).is_some()
        };
        assert!(load(json!("")));
        assert!(load(json!("task")));
        assert!(load(json!("görev")));
        assert!(!load(json!(7)));
        assert!(!load(Value::Null));
        assert!(!load(json!(["task"])));
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f411_snapshot_detail_type_boundaries() {
        let load = |detail: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": detail, "depends_on": [],
                               "done": false, "owner": null, "summary": null}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).is_some()
        };
        assert!(load(json!("")));
        assert!(load(json!("detail")));
        assert!(load(json!("satır\niki")));
        assert!(!load(json!(false)));
        assert!(!load(Value::Null));
        assert!(!load(json!({"detail": "text"})));
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f412_snapshot_summary_type_boundaries() {
        let load = |summary: Value| {
            let boards = Boards::new();
            boards.load(
                "p",
                json!({
                    "next": 2,
                    "tasks": [{"id": "t-1", "title": "task", "detail": "", "depends_on": [],
                               "done": false, "owner": "alpha/a", "summary": summary}],
                    "leases": []
                })
                .to_string()
                .as_bytes(),
                0,
            );
            boards.snapshot("p", 0).is_some()
        };
        assert!(load(Value::Null));
        assert!(load(json!("")));
        assert!(load(json!("handoff")));
        assert!(!load(json!(1)));
        assert!(!load(json!(true)));
        assert!(!load(json!({"text": "handoff"})));
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f413_snapshot_counter_type_boundaries() {
        let load = |next: Option<Value>| {
            let boards = Boards::new();
            let mut snapshot = json!({"tasks": [], "leases": []});
            if let Some(next) = next {
                snapshot["next"] = next;
            }
            boards.load("p", snapshot.to_string().as_bytes(), 0);
            boards.snapshot("p", 0).is_some()
        };
        assert!(load(Some(json!(1))));
        assert!(load(Some(json!(42))));
        assert!(load(Some(json!(u64::MAX - 1))));
        assert!(!load(None));
        assert!(!load(Some(json!("1"))));
        assert!(!load(Some(json!(-1))));
        println!("FIX VERIFIED");
    }

    #[test]
    fn verifies_f414_live_lease_id_capacity_boundaries() {
        let load = |next: u64, expires: &[u64], now: u64| {
            let boards = Boards::new();
            let leases: Vec<Value> = expires
                .iter()
                .enumerate()
                .map(|(index, expires)| {
                    json!({"path": format!("src/{index}"), "holder": "alpha/a",
                           "expires_at_ms": expires})
                })
                .collect();
            boards.load(
                "p",
                json!({"next": next, "tasks": [], "leases": leases})
                    .to_string()
                    .as_bytes(),
                now,
            );
            boards.snapshot("p", now).is_some()
        };
        assert!(load(u64::MAX - 3, &[10_000, 10_000], 0));
        assert!(load(u64::MAX - 2, &[10_000, 10_000], 0));
        assert!(load(u64::MAX - 1, &[10_000], 0));
        assert!(!load(u64::MAX - 1, &[10_000, 10_000], 0));
        assert!(load(u64::MAX - 1, &[1, 2], 10));
        println!("FIX VERIFIED");
    }

    /// ADR-0177 (a): a full shared board refuses an agent's new card only when nothing finished can make room. An owner's create already
    /// archives the oldest Done cards; an agent's create now does the same, and a board with no Done card still answers `board.full`.
    #[test]
    fn an_agents_create_on_a_full_board_archives_the_oldest_done_cards_like_an_owners_create() {
        use agora_core::TaskId;
        use agora_mesh::broker::{TaskEntry, TaskStatus, MAX_SHARED_ACTIVE_TASKS};
        let answer = |a: &Answer| serde_json::from_str::<Value>(&text(a)).unwrap();
        let v = view(&["alpha", "beta"]);
        let rows = |done: usize| -> Vec<TaskEntry> {
            (1..=MAX_SHARED_ACTIVE_TASKS)
                .map(|id| TaskEntry {
                    id: TaskId::new(format!("t-{id}")),
                    project: "p".into(),
                    title: "fixture".into(),
                    detail: String::new(),
                    depends_on: Vec::new(),
                    parent_task_id: None,
                    status: if id <= done {
                        TaskStatus::Done
                    } else {
                        TaskStatus::Open
                    },
                    owner: (id <= done).then(|| AgentId::new("alpha/a")),
                    creator: None,
                    summary: None,
                    review: None,
                    fields: None,
                    reviews: None,
                    holders: Default::default(),
                    authors: Default::default(),
                })
                .collect()
        };
        let board = |done: usize| {
            let b = Boards::new();
            {
                let mut guard = b.by_project.lock().unwrap();
                let mesh = guard
                    .entry("p".to_string())
                    .or_insert_with(|| agora_mesh::broker::Mesh::new(Default::default()));
                mesh.import_tasks(MAX_SHARED_ACTIVE_TASKS as u64 + 1, &rows(done));
            }
            b
        };
        let active = |b: &Boards| b.by_project.lock().unwrap()["p"].active_task_count("p");

        // Control: nothing finished, so nothing can make room.
        let full = board(0);
        let refused = run(
            &full,
            &v,
            "alpha",
            "task_create",
            json!({"title": "new"}),
            0,
        );
        assert_eq!(code(&refused), "board.full");
        assert_eq!(active(&full), MAX_SHARED_ACTIVE_TASKS);

        // Three finished cards: the oldest by number is archived and the new card fits.
        let b = board(3);
        let made = answer(&run(
            &b,
            &v,
            "alpha",
            "task_create",
            json!({"title": "new"}),
            0,
        ));
        assert!(made["task_id"].as_str().is_some(), "{made}");
        assert_eq!(active(&b), MAX_SHARED_ACTIVE_TASKS);
        let archived = |id: &str| {
            b.by_project.lock().unwrap()["p"]
                .board_task("p", id)
                .unwrap()
                .fields
                .is_some_and(|f| f.archived)
        };
        assert!(archived("t-1"), "the oldest Done card is archived");
        assert!(!archived("t-2") && !archived("t-3"));
        assert_eq!(active(&b), MAX_SHARED_ACTIVE_TASKS);
    }

    /// ADR-0177 (a): a create that fails after making room (an unknown dependency) leaves one Done card archived and no card made, once
    /// per limit crossing: the count is then below the limit, so the next failing call archives nothing.
    #[test]
    fn a_failed_create_at_the_limit_archives_at_most_one_done_card() {
        use agora_core::TaskId;
        use agora_mesh::broker::{TaskEntry, TaskStatus, MAX_SHARED_ACTIVE_TASKS};
        let v = view(&["alpha", "beta"]);
        let b = Boards::new();
        let rows: Vec<TaskEntry> = (1..=MAX_SHARED_ACTIVE_TASKS)
            .map(|id| TaskEntry {
                id: TaskId::new(format!("t-{id}")),
                project: "p".into(),
                title: "fixture".into(),
                detail: String::new(),
                depends_on: Vec::new(),
                parent_task_id: None,
                status: if id <= 3 {
                    TaskStatus::Done
                } else {
                    TaskStatus::Open
                },
                owner: (id <= 3).then(|| AgentId::new("alpha/a")),
                creator: None,
                summary: None,
                review: None,
                fields: None,
                reviews: None,
                holders: Default::default(),
                authors: Default::default(),
            })
            .collect();
        {
            let mut guard = b.by_project.lock().unwrap();
            let mesh = guard
                .entry("p".to_string())
                .or_insert_with(|| agora_mesh::broker::Mesh::new(Default::default()));
            mesh.import_tasks(MAX_SHARED_ACTIVE_TASKS as u64 + 1, &rows);
        }
        let active = || b.by_project.lock().unwrap()["p"].active_task_count("p");
        for _ in 0..2 {
            let bad = run(
                &b,
                &v,
                "alpha",
                "task_create",
                json!({"title": "new", "depends_on": ["t-99999"]}),
                0,
            );
            assert!(
                matches!(bad.verdict, Verdict::Done { is_error: true, .. }),
                "{}",
                text(&bad)
            );
        }
        assert_eq!(active(), MAX_SHARED_ACTIVE_TASKS - 1);
    }
}
