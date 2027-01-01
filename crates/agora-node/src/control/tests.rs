use super::*;

#[cfg(test)]
mod resolve_tests {
    use super::*;

    fn entries(list: &[(&str, &str)]) -> Vec<ProjectEntry> {
        list.iter()
            .map(|(id, name)| ProjectEntry {
                id: (*id).into(),
                name: (*name).into(),
                root: PathBuf::from("/x"),
            })
            .collect()
    }

    #[test]
    fn an_id_beats_a_name_and_a_shared_name_is_refused() {
        let c = entries(&[("a", "b"), ("b", "a"), ("c", "same"), ("d", "same")]);
        assert_eq!(resolve_in(&c, "a").map(|p| p.id.as_str()).ok(), Some("a"));
        assert_eq!(resolve_in(&c, "b").map(|p| p.id.as_str()).ok(), Some("b"));
        assert!(resolve_in(&c, "same").is_err());
        assert!(resolve_in(&c, "nope").is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod idempotency_tests {
    use super::*;

    pub(super) fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "git {args:?}");
    }

    /// Whether `sh` (the test agent) can be found on `PATH`, as in `crates/agora/tests/cli.rs`.
    pub(super) fn sh_on_path() -> bool {
        std::env::var_os("PATH").is_some_and(|p| {
            std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
        })
    }

    pub(super) fn agent_of(r: io::Result<Result<v1::CommandOk, v1::ErrorInfo>>) -> String {
        match r {
            Ok(Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::AgentStart(s)),
            })) => s.agent_id,
            other => panic!("not a start: {other:?}"),
        }
    }

    #[test]
    fn a_retry_that_overlaps_its_first_attempt_waits_for_its_answer() {
        // Audit F1360: the cache was checked before and filled after the command ran, so a retry on another connection while the first
        // attempt still ran (a client that timed out and reconnected) ran it again. Gated: the supervisor lock holds the first attempt
        // inside `execute` (it has taken its name number, `names`); the retry is sent; then the lock is let go.
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
            return;
        }
        // The test agent is `sh` (#972): Git for Windows puts it on PATH only with its `usr\bin`.
        if !sh_on_path() {
            crate::log_line!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-idem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: "p".into(),
                name: "proj".into(),
                root: repo,
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        let server = ControlServer::start(&sock, Arc::clone(&ctx)).unwrap();
        let attempt = |sock: PathBuf| {
            std::thread::spawn(move || {
                let mut c = Client::connect(&sock).unwrap();
                let start = Cmd::AgentStart(v1::AgentStart {
                    kind: "shell".into(),
                    ..Default::default()
                });
                c.call_with_key("k", start)
            })
        };
        let names_reach = |want: u64, limit: Duration| {
            let end = Instant::now() + limit;
            while ctx.names.load(Ordering::SeqCst) < want {
                if Instant::now() >= end {
                    return false;
                }
                std::thread::yield_now();
            }
            true
        };
        let held = ctx.supervisor.lock().unwrap();
        let first = attempt(sock.clone());
        assert!(
            names_reach(1, Duration::from_secs(20)),
            "the first attempt never ran"
        );
        let retry = attempt(sock.clone());
        // Unfixed, the retry reaches `execute` too; fixed, it waits for the first answer and this times out.
        let _ = names_reach(2, Duration::from_secs(3));
        drop(held);
        let (a, b) = (
            agent_of(first.join().unwrap()),
            agent_of(retry.join().unwrap()),
        );
        let started = ctx.sup().list();
        for v in &started {
            let _ = ctx.sup().stop(&v.id);
        }
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(started.len(), 1, "the retry started a second agent");
        assert_eq!(a, b, "both attempts get the one answer");
    }

    /// t-17908: the commands behind a repeated prompt go on once the first attempt has its place, and for one repeat of a key only: any
    /// other holds its connection until the answer, so a key sent again and again starts no pile of threads.
    #[test]
    fn only_one_repeat_of_a_prompt_waits_beside_its_connection() {
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(Supervisor::new(
                crate::supervisor::SupervisorConfig {
                    node: agora_core::NodeId::new("n"),
                    restart: crate::supervisor::RestartPolicy::default(),
                    terminal: crate::terminal::TerminalOptions::default(),
                    limits: crate::supervisor::NodeLimits::default(),
                },
            ))),
            Vec::new(),
            PathBuf::new(),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        assert!(!ctx.repeat_goes_on("k"), "no attempt runs");
        let Ok(claim) = ctx.claim("k") else {
            panic!("the key is new");
        };
        let (went, goes) = std::sync::mpsc::channel();
        let first = {
            let ctx = Arc::clone(&ctx);
            std::thread::spawn(move || went.send(ctx.repeat_goes_on("k")).unwrap())
        };
        assert!(
            goes.recv_timeout(Duration::from_millis(200)).is_err(),
            "the first attempt has no place yet"
        );
        ctx.placed("k");
        assert!(goes.recv_timeout(Duration::from_secs(20)).unwrap());
        first.join().unwrap();
        assert!(!ctx.repeat_goes_on("k"), "one waits already");
        drop(claim);
        assert!(!ctx.repeat_goes_on("k"), "it ended");
    }

    /// t-14105: reading a folder's changes, and the `git.status` a view that stays open sends, keep the Git watch at its short interval.
    #[test]
    fn a_question_for_a_folders_changes_is_noted_for_the_git_watch() {
        ask_for_changes("asked", git::WINDOW_GIT_TIME);
    }

    #[test]
    fn t18734_an_expired_diff_replies_with_both_parts_cut() {
        ask_for_changes("expired", Duration::from_nanos(1));
    }

    fn ask_for_changes(name: &str, budget: Duration) {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
            return;
        }
        if !sh_on_path() {
            crate::log_line!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let mut ctx = ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: "p".into(),
                name: "proj".into(),
                root: repo,
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        );
        ctx.git_time = budget;
        let ctx = Arc::new(ctx);
        let sock = dir.join("c.sock");
        let server = ControlServer::start(&sock, Arc::clone(&ctx)).unwrap();
        let mut c = Client::connect(&sock).unwrap();
        agent_of(c.call(Cmd::AgentStart(v1::AgentStart {
            kind: "shell".into(),
            ..Default::default()
        })));
        let started = ctx.sup().list();
        let folder = started[0].worktree.clone();
        let worktree_id = folder.to_string_lossy().into_owned();
        let mut asked = Vec::new();
        for cmd in [
            Cmd::GitDiff(v1::GitDiff {
                worktree_id: worktree_id.clone(),
                ..Default::default()
            }),
            Cmd::GitStatus(v1::GitStatus { worktree_id }),
        ] {
            ctx.git_asked.forget();
            asked.push(ctx.git_asked.lately(&folder, Instant::now()));
            if budget == git::WINDOW_GIT_TIME {
                assert!(c.call(cmd).unwrap().is_ok());
            } else {
                let diff_request = matches!(cmd, Cmd::GitDiff(_));
                let request = v1::CommandRequest {
                    request_id: format!("read-{}", asked.len()),
                    command: Some(cmd),
                    ..Default::default()
                };
                let answer = c.request(&request, Duration::from_secs(5)).unwrap().result;
                if diff_request {
                    let Some(Res::Ok(v1::CommandOk {
                        result: Some(v1::command_ok::Result::GitDiff(diff)),
                    })) = answer
                    else {
                        panic!("expected cut diff, got {answer:?}");
                    };
                    assert!(diff.diff_truncated && diff.paths_truncated);
                } else {
                    assert!(
                        matches!(answer, Some(Res::Err(ref e)) if e.code == "node.timeout"),
                        "{answer:?}"
                    );
                }
            }
            asked.push(ctx.git_asked.lately(&folder, Instant::now()));
        }
        for v in &started {
            let _ = ctx.sup().stop(&v.id);
        }
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(asked, [false, true, false, true]);
    }

    /// ADR-0108: a node with a ledger and a saving chat board, its transcript writer running.
    struct Forgetting {
        ctx: ControlContext,
        ledger: Arc<crate::ledger::Ledger>,
        store: Arc<crate::transcript::Store>,
        stop: Arc<AtomicBool>,
        writer: Option<JoinHandle<()>>,
        dir: PathBuf,
    }

    impl Forgetting {
        fn new(
            tag: &str,
            sup: Supervisor,
            projects: Vec<ProjectEntry>,
            ledger: crate::ledger::Ledger,
            dir: PathBuf,
        ) -> Self {
            let data = dir.join("data");
            let store = Arc::new(crate::transcript::Store::new(
                &data,
                crate::transcript::Limits::default(),
                None,
            ));
            let chat = Arc::new(crate::chat::ChatBoard::saving(Arc::clone(&store)));
            let stop = Arc::new(AtomicBool::new(false));
            let writer = crate::transcript::spawn_writer(
                Arc::clone(&chat),
                Box::new(|_: &[String]| HashMap::new()),
                Arc::clone(&stop),
            )
            .unwrap();
            let ledger = Arc::new(ledger);
            let ctx = ControlContext::new(
                Arc::new(Mutex::new(sup)),
                projects,
                dir.join(format!("worktrees-{tag}")),
                "n".into(),
                None,
                None,
                None,
                chat,
            )
            .with_ledger(Arc::clone(&ledger));
            Self {
                ctx,
                ledger,
                store,
                stop,
                writer,
                dir,
            }
        }

        /// The agent's two files, written as a node that ran it left them.
        fn files(&self, agent: &str) -> (PathBuf, PathBuf) {
            let path = self.store.path(agent).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"{\"format\":\"chat-transcript\",\"version\":1}\n").unwrap();
            let earlier = path.with_file_name(format!("{agent}.earlier.jsonl"));
            std::fs::write(&earlier, b"{}\n").unwrap();
            (path, earlier)
        }

        fn forget(&self, agent: &str) -> Result<v1::CommandOk, Error> {
            execute(
                &self.ctx,
                &Cmd::AgentForget(v1::AgentForget {
                    agent_id: agent.into(),
                }),
            )
        }
    }

    impl Drop for Forgetting {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(w) = self.ctx.chat.wake() {
                w.notify();
            }
            if let Some(w) = self.writer.take() {
                let _ = w.join();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// t-17716: every window asks for the kinds as it opens, and their programs are searched on the disk; no one waits for that search.
    #[test]
    fn the_kinds_programs_are_looked_for_with_the_supervisor_free() {
        let dir = forget_dir("kinds");
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"alpha\"\ndisplay_name = \"Alpha\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"no-such-program-17716\"]\n",
            )
            .unwrap(),
        );
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(sup)),
            Vec::new(),
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        );
        let looks = Arc::new(Mutex::new(Vec::new()));
        let (seen, shared) = (Arc::clone(&looks), Arc::clone(&ctx.supervisor));
        crate::supervisor::AT_KIND_LOOK.set(Some(Box::new(move || {
            seen.lock().unwrap().push(shared.try_lock().is_ok());
        })));
        let answer = execute(&ctx, &Cmd::AgentKinds(v1::AgentKinds {}));
        crate::supervisor::AT_KIND_LOOK.set(None);
        assert_eq!(*looks.lock().unwrap(), [true], "one look, the lock let go");
        let Some(v1::command_ok::Result::AgentKinds(list)) = answer.unwrap().result else {
            panic!("no kinds");
        };
        let alpha = list.kinds.iter().find(|k| k.kind == "alpha").unwrap();
        assert!(!alpha.installed);
        let sup = ctx.sup();
        for k in sup.kinds() {
            assert!(sup.offers_kind(&k.kind), "{}", k.kind);
        }
        assert!(!sup.offers_kind("no-such-kind"));
        drop(sup);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-10929: a start reads the manifests folder again only when a file in it changed (its name, size or modified time); a file that
    /// does not load is tried again on every reload, as before.
    #[test]
    fn a_reload_reads_the_manifests_again_only_when_the_folder_changed() {
        let dir = forget_dir("reload");
        let manifests = dir.join("manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        let toml = |kind: &str, name: &str| {
            format!("kind = \"{kind}\"\ndisplay_name = \"{name}\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n")
        };
        let alpha = manifests.join("alpha.toml");
        std::fs::write(&alpha, toml("alpha", "Alpha")).unwrap();
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(bare_supervisor())),
            Vec::new(),
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_manifests_dir(manifests.clone());
        let name = |ctx: &ControlContext, kind: &str| {
            ctx.sup()
                .kinds()
                .into_iter()
                .find(|k| k.kind == kind)
                .map(|k| k.display_name)
        };
        assert!(ctx.reload_manifests(), "the first reload reads the folder");
        assert_eq!(name(&ctx, "alpha").as_deref(), Some("Alpha"));
        assert!(
            !ctx.reload_manifests(),
            "nothing changed: nothing is read again"
        );
        // A changed file is read again.
        std::fs::write(&alpha, toml("alpha", "Alpha two")).unwrap();
        assert!(ctx.reload_manifests());
        assert_eq!(name(&ctx, "alpha").as_deref(), Some("Alpha two"));
        assert!(!ctx.reload_manifests());
        // So is one only touched (same size, a new modified time).
        std::fs::File::options()
            .write(true)
            .open(&alpha)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(10))
            .unwrap();
        assert!(ctx.reload_manifests());
        assert!(!ctx.reload_manifests());
        // A new file is read.
        std::fs::write(manifests.join("beta.toml"), toml("beta", "Beta")).unwrap();
        assert!(ctx.reload_manifests());
        assert_eq!(name(&ctx, "beta").as_deref(), Some("Beta"));
        assert!(!ctx.reload_manifests());
        // A file that does not parse is tried again each time, so a fix that keeps its size and time is still seen.
        std::fs::write(manifests.join("broken.toml"), "kind = [").unwrap();
        assert!(ctx.reload_manifests());
        assert!(ctx.reload_manifests());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn bare_supervisor() -> Supervisor {
        Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        })
    }

    fn forget_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("agora-ctl-forget-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn started(id: &str) -> v1::event::Body {
        v1::event::Body::AgentStarted(v1::AgentStarted {
            agent_id: id.into(),
            project_id: "p".into(),
            node_id: "n".into(),
            worktree_id: "/wt/x".into(),
            kind: "fake".into(),
            level: 2,
            ..Default::default()
        })
    }

    /// ADR-0156 decision 1 (t-2154): a node whose policy does not share its plan limits takes no quota group: both commands are the
    /// missing capability `usage.quota_routes.v1`, before any signature is looked at.
    #[test]
    fn quota_groups_are_a_missing_capability_while_the_machine_does_not_share() {
        let dir = forget_dir("quota-groups-off");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new(
            "quota-groups-off",
            bare_supervisor(),
            Vec::new(),
            ledger,
            dir,
        );
        for cmd in [
            Cmd::QuotaGroupSet(v1::QuotaGroupSet::default()),
            Cmd::QuotaGroupClear(v1::QuotaGroupClear::default()),
        ] {
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing, "{cmd:?}");
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::QUOTA_ROUTES_V1.into()
                ))
            );
        }
    }

    /// ADR-0210: once the stop of a pause began, a prompt for an agent of it is refused rather than lost with it.
    #[test]
    fn a_prompt_for_an_agent_whose_pause_stops_it_is_refused() {
        use crate::pause::{Pause, Running, Seen, Turn};
        struct NoMail;
        impl crate::pause_run::Mail for NoMail {
            fn tell(&self, _: &crate::pause_run::Person, _: &AgentId, _: &str) -> Option<String> {
                None
            }
            fn unread(&self, _: &AgentId, _: &str) -> bool {
                false
            }
            fn take_back(&self, _: &AgentId, _: &str) -> bool {
                false
            }
        }
        let dir = forget_dir("pause-prompt");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new("pause-prompt", bare_supervisor(), Vec::new(), ledger, dir);
        let run = Arc::clone(n.ctx.sup().pauses());
        let t = std::time::Instant::now();
        let ask = crate::pause_run::Ask {
            id: "p1".into(),
            scope: None,
            by: crate::pause_run::Person {
                id: "person:p".into(),
                name: "P".into(),
            },
            text: "save".into(),
            off_text: "go on".into(),
            go_on: true,
            wait: Duration::from_secs(60),
        };
        run.open(ask, t).unwrap();
        let seen = Seen {
            turn: Turn::Runs,
            asks: false,
            queued: false,
            told: false,
            parent: None,
        };
        let project = "x".to_string();
        let agents =
            std::collections::BTreeMap::from([("agent-1".to_string(), Running { project, seen })]);
        let look = || run.look(agents.clone(), &NoMail, |_: &str, _: &str| false, t);
        let prompt = || {
            execute(
                &n.ctx,
                &Cmd::AgentPrompt(v1::AgentPrompt {
                    agent_id: "agent-1".into(),
                    text: "one more thing".into(),
                    attachment_ids: Vec::new(),
                }),
            )
            .unwrap_err()
            .code
        };
        look();
        assert_eq!(prompt(), ErrorCode::AgentNotFound, "taken until the stop");
        run.change("p1", Pause::stop_now).unwrap();
        look();
        assert_eq!(prompt(), ErrorCode::AgentPausing);
    }

    /// ADR-0210: a person's stop of a paused agent after the node restarted (only the ledger knows it) is a no to its going on.
    #[test]
    fn a_stop_of_a_paused_agent_only_the_ledger_knows_ends_its_pause() {
        let dir = forget_dir("pause-stop");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let started = v1::AgentStarted {
            agent_id: "agent-1".into(),
            kind: "claude-code".into(),
            ..Default::default()
        };
        ledger.observe(&v1::event::Body::AgentStarted(started), 1);
        let mark = mark_of("p1");
        assert!(ledger.pause_stop("agent-1", &mark, 2).unwrap());
        let exited = v1::AgentExited {
            agent_id: "agent-1".into(),
            exit_code: crate::ledger::STOPPED_ON_REQUEST,
            ..Default::default()
        };
        ledger.observe(&v1::event::Body::AgentExited(exited), 3);
        assert!(ledger.get("agent-1").unwrap().paused().is_some());
        let n = Forgetting::new("pause-stop", bare_supervisor(), Vec::new(), ledger, dir);
        let stop = Cmd::AgentStop(v1::AgentStop {
            agent_id: "agent-1".into(),
            ..Default::default()
        });
        assert!(execute(&n.ctx, &stop).is_ok());
        let e = n.ledger.get("agent-1").unwrap();
        assert!(e.ended && e.paused().is_none(), "{e:?}");
    }

    #[test]
    fn an_image_chunk_for_an_absent_agent_is_refused_before_any_file_is_written() {
        let dir = forget_dir("attach-missing");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new(
            "attach-missing",
            bare_supervisor(),
            Vec::new(),
            ledger,
            dir.clone(),
        );
        let e = execute(
            &n.ctx,
            &Cmd::AgentAttach(v1::AgentAttach {
                agent_id: "a1".into(),
                attachment_id: vec![7; 16],
                mime: "image/png".into(),
                index: 0,
                total: 1,
                size: 8,
                data: b"\x89PNG\r\n\x1a\n".to_vec(),
            }),
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentNotFound);
        assert!(!dir.join("data/attachments").exists());
    }

    /// ADR-0210: the limits of a pause and the machine's own setting, on a node that runs nothing. Nobody is told in these.
    #[test]
    fn a_pause_is_refused_before_anybody_is_told_and_the_setting_is_kept() {
        use v1::AgentsPauseAfterRestart as After;
        let dir = forget_dir("pause-setting");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let mut n = Forgetting::new(
            "pause-setting",
            bare_supervisor(),
            Vec::new(),
            ledger,
            dir.clone(),
        );
        n.ctx.pauses_data = Some(dir.clone());
        let policy = dir.join(crate::daemon::POLICY_FILE);
        let ask = |id: &str, project: &str, after: After, save: bool| {
            Cmd::AgentsPause(v1::AgentsPause {
                pause_id: id.into(),
                project_id: project.into(),
                message: "Save.".into(),
                off_message: "Go on.".into(),
                wait_ms: 1000,
                after_restart: after as i32,
                save_setting: save,
                authorization: None,
            })
        };
        let look = |ctx: &ControlContext| {
            let cmd = Cmd::AgentsPausePreview(v1::AgentsPausePreview::default());
            match execute(ctx, &cmd).unwrap().result {
                Some(v1::command_ok::Result::AgentsPausePreview(p)) => p,
                other => panic!("{other:?}"),
            }
        };
        let said = |ctx: &ControlContext, cmd: &Cmd| match execute(ctx, cmd).unwrap().result {
            Some(v1::command_ok::Result::AgentsPause(p)) => p,
            other => panic!("{other:?}"),
        };
        let code = |ctx: &ControlContext, cmd: &Cmd| execute(ctx, cmd).unwrap_err().code;
        let first = look(&n.ctx);
        assert_eq!(first.after_restart(), After::Wait);
        assert!(!first.starts_by_itself && first.rows.is_empty());

        std::fs::write(&policy, "resume.after_pause = off\n").unwrap();
        assert_eq!(look(&n.ctx).go_on_refused, "policy");
        let go_on = ask("p-1", "a", After::GoOn, true);
        assert_eq!(code(&n.ctx, &go_on), ErrorCode::NodePolicyDenied);
        assert!(!n.ctx.sup().pauses().any());
        std::fs::remove_file(&policy).unwrap();

        // A system that does not say whether it was restarted has no "go on".
        let known = agora_platform::boot_id().is_some();
        assert_eq!(look(&n.ctx).go_on_refused.is_empty(), known);
        if known {
            let is = said(&n.ctx, &go_on);
            assert_eq!(
                (is.phase(), is.person_id.as_str()),
                (v1::AgentsPausePhase::Waiting, "owner")
            );
            assert_eq!(is.after_restart(), After::GoOn);
            assert_eq!(look(&n.ctx).after_restart(), After::GoOn);
            // The machine's setting, for one that names none; the policy still wins over it.
            let b = said(&n.ctx, &ask("p-2", "b", After::Unspecified, false));
            assert_eq!(b.after_restart(), After::GoOn);
            std::fs::write(&policy, "resume.after_pause = off\n").unwrap();
            assert_eq!(look(&n.ctx).after_restart(), After::Wait);
            let c = said(&n.ctx, &ask("p-3", "c", After::Unspecified, false));
            assert_eq!(c.after_restart(), After::Wait);
            assert_eq!(
                said(&n.ctx, &go_on).after_restart(),
                After::GoOn,
                "asked again"
            );
        } else {
            for (id, project) in [("p-1", "a"), ("p-2", "b"), ("p-3", "c")] {
                said(&n.ctx, &ask(id, project, After::Wait, false));
            }
        }
        let same = ask("p-9", "a", After::Wait, false);
        assert_eq!(code(&n.ctx, &same), ErrorCode::AgentPauseOpen);
        let whole = ask("p-9", "", After::Wait, false);
        assert_eq!(code(&n.ctx, &whole), ErrorCode::AgentPauseOpen);
        for i in 4..=crate::pause::MAX_PAUSES {
            said(
                &n.ctx,
                &ask(&format!("p-{i}"), &format!("x{i}"), After::Wait, false),
            );
        }
        let ninth = ask("p-9", "z", After::Wait, false);
        assert_eq!(code(&n.ctx, &ninth), ErrorCode::NodeResourceLimit);

        let change = |id: &str, kind: v1::AgentsPauseChangeKind, wait_ms: u64| {
            Cmd::AgentsPauseChange(v1::AgentsPauseChange {
                pause_id: id.into(),
                change: kind as i32,
                wait_ms,
            })
        };
        use v1::AgentsPauseChangeKind as Kind;
        for (id, kind, wait) in [
            ("p-1", Kind::Unspecified, 1),
            ("p-1", Kind::WaitLonger, 0),
            ("p-1", Kind::WaitLonger, 7_200_001),
            ("p/1", Kind::Cancel, 0),
        ] {
            let e = code(&n.ctx, &change(id, kind, wait));
            assert_eq!(e, ErrorCode::ProtocolInvalidMessage);
        }
        let none = change("p-9", Kind::Cancel, 0);
        assert_eq!(code(&n.ctx, &none), ErrorCode::AgentPauseGone);
        let before = said(&n.ctx, &ask("p-1", "a", After::Wait, false)).ends_at_ms;
        let longer = said(&n.ctx, &change("p-1", Kind::WaitLonger, 60_000)).ends_at_ms;
        assert!(
            longer.abs_diff(before + 60_000) < 1_000,
            "{before} {longer}"
        );
        let off = said(&n.ctx, &change("p-1", Kind::Cancel, 0));
        assert_eq!(off.phase(), v1::AgentsPausePhase::Cancelled);
        let resume = Cmd::AgentsResume(v1::AgentsResume::default());
        assert_eq!(code(&n.ctx, &resume), ErrorCode::AgentPauseGone);
    }

    /// ADR-0210: a node without its data folder set answers each command of a pause with the missing capability.
    #[test]
    fn a_pause_is_a_missing_capability_where_the_node_does_not_pause() {
        let dir = forget_dir("pause-missing");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new(
            "pause-missing",
            bare_supervisor(),
            Vec::new(),
            ledger,
            dir.clone(),
        );
        for cmd in [
            Cmd::AgentsPausePreview(v1::AgentsPausePreview::default()),
            Cmd::AgentsPause(v1::AgentsPause::default()),
            Cmd::AgentsPauseChange(v1::AgentsPauseChange::default()),
            Cmd::AgentsResume(v1::AgentsResume::default()),
        ] {
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing);
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str("agents.pause.v1".into()))
            );
        }
        // ADR-0067 Amendment B: the same for the public name of a proxy.
        let proxy = Cmd::RemoteProxy(v1::RemoteProxy::default());
        let e = execute(&n.ctx, &proxy).unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing);
    }

    /// ADR-0196 (B): a take answers an offer's full address for its own agent alone, while the machine's policy sends opens to the
    /// window; without the offer table, or with `links.open_in = here`, it is the missing capability `open_url.v1`.
    #[test]
    fn an_open_offer_is_taken_only_for_its_own_agent_and_while_the_policy_offers_it() {
        let dir = forget_dir("open-url");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let mut n = Forgetting::new(
            "open-url",
            bare_supervisor(),
            Vec::new(),
            ledger,
            dir.clone(),
        );
        let take = |agent: &str, offer: &str| {
            Cmd::OpenUrlTake(v1::OpenUrlTake {
                agent_id: agent.into(),
                offer_id: offer.into(),
            })
        };
        let missing = |e: Error| {
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing);
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::OPEN_URL_V1.into()
                ))
            );
        };
        missing(execute(&n.ctx, &take("a1", "o-1")).unwrap_err());
        let url = "https://auth.example.com/authorize?state=s&code_challenge=c";
        let offers = Arc::new(Mutex::new(crate::open_url::Offers::default()));
        let offered = offers
            .lock()
            .unwrap()
            .offer(
                "a1",
                crate::open_url::parse(url).unwrap(),
                std::time::Instant::now(),
                0,
            )
            .unwrap();
        let data = dir.join("data");
        n.ctx.open_urls = Some((Arc::clone(&offers), data.clone()));
        let ok = execute(&n.ctx, &take("a1", &offered.offer_id)).unwrap();
        assert_eq!(
            ok.result,
            Some(v1::command_ok::Result::OpenUrlTaken(v1::OpenUrlTaken {
                url: url.into()
            }))
        );
        // Another agent's offer, or one that is not there, is refused as ended, and says nothing of the address.
        for (agent, offer) in [("a2", offered.offer_id.as_str()), ("a1", "o-9")] {
            let e = execute(&n.ctx, &take(agent, offer)).unwrap_err();
            assert_eq!(e.code, ErrorCode::OpenUrlRefused);
            assert_eq!(
                e.params.get("reason"),
                Some(&agora_protocol::ParamValue::Str("expired".into()))
            );
        }
        std::fs::write(
            data.join(crate::daemon::POLICY_FILE),
            "links.open_in = here\n",
        )
        .unwrap();
        missing(execute(&n.ctx, &take("a1", &offered.offer_id)).unwrap_err());
    }

    /// ADR-0196 (D2): a close needs the browser table (`browser.seen.v1`, else the capability is missing), and ends nothing for a browser
    /// the node did not say, or one whose agent no longer runs here: both are `browser.gone`.
    #[test]
    fn a_browser_close_ends_only_a_browser_the_node_said_in_a_running_agents_tree() {
        let dir = forget_dir("browser-close");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let mut n = Forgetting::new("browser-close", bare_supervisor(), Vec::new(), ledger, dir);
        let close = |agent: &str, browser: &str| {
            Cmd::BrowserClose(v1::BrowserClose {
                agent_id: agent.into(),
                browser_id: browser.into(),
            })
        };
        let e = execute(&n.ctx, &close("a1", "b-1")).unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing);
        assert_eq!(
            e.params.get("capability"),
            Some(&agora_protocol::ParamValue::Str(
                agora_protocol::handshake::BROWSER_SEEN_V1.into()
            ))
        );
        let table = Arc::new(Mutex::new(crate::browser_notice::Browsers::default()));
        table.lock().unwrap().round(
            vec![crate::browser_notice::Found {
                agent: agora_core::AgentId::new("a1"),
                pid: std::process::id(),
                started: 1,
                root: agora_platform::browsers::BrowserRoot {
                    kind: agora_platform::browsers::BrowserKind::Chromium,
                    headed: true,
                    devtools_port: 0,
                    auto_port: false,
                    allow_origins: String::new(),
                },
            }],
            std::time::Instant::now(),
            crate::browser_notice::Renew::Late,
        );
        n.ctx.browsers = Some(Arc::clone(&table));
        // Not said, another agent's, and said but its agent does not run here: all `browser.gone`, and this process is untouched.
        for (agent, browser) in [("a1", "b-9"), ("a2", "b-1"), ("a1", "b-1")] {
            let e = execute(&n.ctx, &close(agent, browser)).unwrap_err();
            assert_eq!(e.code, ErrorCode::BrowserGone, "{agent} {browser}");
        }
    }

    /// ADR-0163 (t-6186): a node with no board of its own takes no `BoardEdit`: each is the missing capability `board.stage.v1`, which
    /// only a node with its own board offers (the shared board's edits are the hub's).
    #[test]
    fn a_node_without_its_own_board_takes_no_board_edit() {
        let dir = forget_dir("board-stage-off");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new(
            "board-stage-off",
            bare_supervisor(),
            Vec::new(),
            ledger,
            dir,
        );
        let edit = |edit| {
            Cmd::BoardEdit(v1::BoardEdit {
                project_id: "p".into(),
                edit: Some(edit),
            })
        };
        for (cmd, cap) in [
            (
                edit(v1::board_edit::Edit::Change(v1::BoardTaskChange {
                    task_id: "t-1".into(),
                    stage: Some(v1::TaskStage::Todo as i32),
                    ..Default::default()
                })),
                agora_protocol::handshake::BOARD_STAGE_V1,
            ),
            (
                edit(v1::board_edit::Edit::Reopen(v1::BoardTaskReopen {
                    task_id: "t-1".into(),
                    stage: v1::TaskStage::Todo as i32,
                })),
                agora_protocol::handshake::BOARD_STAGE_V1,
            ),
            (
                edit(v1::board_edit::Edit::Create(v1::BoardTaskCreate {
                    title: "Next".into(),
                    stage: v1::TaskStage::Todo as i32,
                    ..Default::default()
                })),
                agora_protocol::handshake::BOARD_STAGE_V1,
            ),
            // ADR-0163 Amendment A (t-6360): a node without its own board offers neither board.stage.v1 nor board.finish.v1.
            (
                edit(v1::board_edit::Edit::Finish(v1::BoardTaskFinish {
                    task_id: "t-1".into(),
                    target: v1::TaskFinishTarget::Done as i32,
                    ..Default::default()
                })),
                agora_protocol::handshake::BOARD_FINISH_V1,
            ),
            (
                edit(v1::board_edit::Edit::Finish(v1::BoardTaskFinish {
                    task_id: "t-1".into(),
                    target: v1::TaskFinishTarget::Review as i32,
                    ..Default::default()
                })),
                agora_protocol::handshake::BOARD_FINISH_V1,
            ),
        ] {
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing, "{cmd:?}");
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(cap.into()))
            );
        }
    }

    /// ADR-0163 (t-6381): a node with no board of its own answers no `TaskRead` (the shared board's is the hub's): the missing capability
    /// `task.read.local.v1`, which only a node with its own board offers.
    #[test]
    fn a_node_without_its_own_board_answers_no_task_read() {
        let dir = forget_dir("task-read-off");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new("task-read-off", bare_supervisor(), Vec::new(), ledger, dir);
        let cmd = Cmd::TaskRead(v1::TaskRead {
            project_id: "p".into(),
            task_id: "t-1".into(),
        });
        let e = execute(&n.ctx, &cmd).unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing);
        assert_eq!(
            e.params.get("capability"),
            Some(&agora_protocol::ParamValue::Str(
                agora_protocol::handshake::TASK_READ_LOCAL_V1.into()
            ))
        );
    }

    /// ADR-0156 slice 3 (t-3205 schema step; S5, S6, S8b): a node with no board of its own takes no transfer and no Take back: each is
    /// the missing capability `task.transfer.v1`. The hub's checkpoint probe is taken by every node (S8b): here it names a project this
    /// node does not hold.
    #[test]
    fn a_transfer_and_a_checkpoint_probe_are_a_missing_capability_until_this_node_takes_them() {
        let dir = forget_dir("transfer-off");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new("transfer-off", bare_supervisor(), Vec::new(), ledger, dir);
        for cmd in [
            Cmd::TaskTransfer(v1::TaskTransfer {
                project_id: "p".into(),
                task_id: "t-1".into(),
                transfer_id: vec![7; 16],
                claim_revision: 3,
                local_board_node_id: "n".into(),
                ..Default::default()
            }),
            Cmd::TaskTakeBack(v1::TaskTakeBack {
                project_id: "p".into(),
                task_id: "t-1".into(),
                claim_revision: 3,
                local_board_node_id: "n".into(),
            }),
        ] {
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing, "{cmd:?}");
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::TASK_TRANSFER_V1.into()
                ))
            );
        }
        let probe = Cmd::TaskCheckpointProbe(v1::TaskCheckpointProbe {
            project_id: "p".into(),
            checkpoint: Some(v1::TaskCheckpoint::default()),
            agent_id: "agent-1".into(),
            leader_transfer: None,
        });
        let e = execute(&n.ctx, &probe).unwrap_err();
        assert_eq!(
            (e.code, e.params.get("field")),
            (
                ErrorCode::ProtocolInvalidMessage,
                Some(&agora_protocol::ParamValue::Str("project_id".into()))
            )
        );
    }

    /// ADR-0169 Amendment A (t-6269 S3d-3a): a dispatch carrying a flow's give goes only to whoever checks a flow's give here; a node with
    /// none answers the missing capability `flow.shared.v1`, before anything else is looked at: never carried out as a person's
    /// dispatch, with or without a leader's give beside it.
    #[test]
    fn a_flows_give_with_nobody_to_check_it_is_a_missing_capability() {
        let dir = forget_dir("flow-give-off");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new("flow-give-off", bare_supervisor(), Vec::new(), ledger, dir);
        let give = || {
            Some(v1::FlowGive {
                flow_sha256: vec![3; 32],
                slot: "developer".into(),
                team_version: 8,
            })
        };
        for cmd in [
            Cmd::TaskDispatch(v1::TaskDispatch {
                project_id: "p".into(),
                task_id: "t-1".into(),
                agent_id: "agent-1".into(),
                by_user: "flow:lead-dev-review".into(),
                flow_give: give(),
                ..Default::default()
            }),
            Cmd::TaskDispatch(v1::TaskDispatch {
                project_id: "p".into(),
                task_id: "t-1".into(),
                agent_id: "agent-1".into(),
                leader_give: Some(Box::new(v1::TeamLeaderGive::default())),
                flow_give: give(),
                ..Default::default()
            }),
        ] {
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing, "{cmd:?}");
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::FLOW_SHARED_V1.into()
                ))
            );
        }
    }

    /// t-3205 S11 (schema step): this node does not check a leader's hand-on yet (S11a), so a dispatch or a probe carrying one is the
    /// missing capability `team.move_on_quota.target.v1`, answered before anything else is looked at: never carried out as the owner's.
    #[test]
    fn a_leaders_hand_on_is_a_missing_capability_until_this_node_checks_it() {
        let dir = forget_dir("leader-transfer-off");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new(
            "leader-transfer-off",
            bare_supervisor(),
            Vec::new(),
            ledger,
            dir,
        );
        let transfer = || {
            Some(Box::new(v1::TeamLeaderTransfer {
                team_version: 7,
                from_run_id: vec![1; 16],
                grant: Some(v1::TeamGrant::default()),
                task_id: "t-1".into(),
                replace_claim_revision: 5,
                transfer_id: vec![2; 16],
            }))
        };
        for cmd in [
            Cmd::TaskDispatch(v1::TaskDispatch {
                project_id: "p".into(),
                task_id: "t-1".into(),
                agent_id: "agent-1".into(),
                dispatch_ref: vec![7; 32],
                leader_transfer: transfer(),
                ..Default::default()
            }),
            Cmd::TaskCheckpointProbe(v1::TaskCheckpointProbe {
                project_id: "p".into(),
                checkpoint: Some(v1::TaskCheckpoint::default()),
                agent_id: "agent-1".into(),
                leader_transfer: transfer(),
            }),
        ] {
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing, "{cmd:?}");
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1.into()
                ))
            );
        }
    }

    /// ADR-0155 slice 2 supplement (t-2128 schema step; S7b, agora-ac's F1): the hub's team statement is never taken from the local
    /// socket, only on the hub link: it answers the missing capability `team.statement.local`, before any idempotency match, and keeps
    /// nothing, while the same statement through the mesh (the uplink's path) is taken.
    #[test]
    fn a_team_statement_from_the_local_socket_is_refused_and_keeps_nothing() {
        struct Nobody;
        impl crate::approvals::Verifier for Nobody {
            fn verify(&self, _: &str, _: &[u8], _: &[u8]) -> bool {
                false
            }
        }
        let dir = forget_dir("statement-local");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let data = dir.join("data");
        let mut n = Forgetting::new(
            "statement-local",
            bare_supervisor(),
            Vec::new(),
            ledger,
            dir,
        );
        let mesh = Arc::new(
            crate::mesh_server::MeshServer::new(
                &data.join("m"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        let approvals = Arc::new(crate::approvals::NodeApprovals::new("n", Box::new(Nobody)));
        let grants =
            crate::grants::Grants::new("n", approvals, crate::grants::SignedCommands::default())
                .with_owner_file(data.join(crate::approvals::TRUSTED_DEVICES_FILE));
        mesh.set_hub_statements(Arc::new(crate::mesh_server::hub_team::HubTeams::open(
            &data,
            Arc::new(grants),
            ["q"],
        )));
        n.ctx.mesh = Some(Arc::clone(&mesh));
        let change = v1::TeamChanged {
            project_id: "q".into(),
            team_version: 3,
            full: true,
            ..Default::default()
        };
        let e = execute(&n.ctx, &Cmd::TeamStatement(change.clone())).unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing);
        assert_eq!(
            e.params.get("capability"),
            Some(&agora_protocol::ParamValue::Str(
                "team.statement.local".into()
            ))
        );
        let kept = mesh.hub_statements().unwrap();
        assert_eq!(kept.kept("q"), None, "the local socket kept nothing");
        assert!(!data.join("hub-teams.json").exists());
        mesh.take_team_statement(&change).unwrap();
        assert_eq!(kept.kept("q").map(|k| k.team_version), Some(3));
    }

    /// ADR-0155 slice 2 (t-2128 schema step): this node takes no leader's grant yet: a grant and an end are both the missing capability
    /// `team.leader_give.v1`, before any signature is looked at.
    #[test]
    fn the_leaders_grant_is_a_missing_capability_until_this_node_takes_it() {
        let dir = forget_dir("team-grant-off");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new("team-grant-off", bare_supervisor(), Vec::new(), ledger, dir);
        for change in [
            v1::team_grant_set::Change::Grant(v1::TeamGrant::default()),
            v1::team_grant_set::Change::End(true),
        ] {
            let cmd = Cmd::TeamGrantSet(v1::TeamGrantSet {
                project_id: "p".into(),
                expected_team_version: 1,
                change: Some(change),
            });
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing, "{cmd:?}");
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::TEAM_LEADER_GIVE_V1.into()
                ))
            );
        }
    }

    /// ADR-0108: forgetting an interrupted agent removes both of its files, empties its ring and drops its Resume offer; a batch the
    /// writer had not written yet never brings the file back.
    /// ADR-0119 schema step: the cross-machine helper requests are named but not offered, so each is refused as `mesh.spawn.remote`.
    #[test]
    fn the_cross_machine_helper_requests_wait_for_their_capability() {
        let dir = forget_dir("helpers");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new("helpers", bare_supervisor(), Vec::new(), ledger, dir);
        for cmd in [
            Cmd::HelperStart(v1::HelperStart::default()),
            Cmd::HelperStartResult(v1::HelperStartResult::default()),
            Cmd::HelperFollow(v1::HelperFollow::default()),
            Cmd::HelperRelease(v1::HelperRelease::default()),
        ] {
            let e = execute(&n.ctx, &cmd).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing, "{cmd:?}");
            assert_eq!(
                e.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(
                    agora_protocol::handshake::MESH_SPAWN_REMOTE.into()
                ))
            );
        }
    }

    #[test]
    fn a_forget_removes_the_conversation_and_the_resume_offer() {
        use agora_adapters::host::ChatItem;
        let dir = forget_dir("ok");
        let data = dir.join("data");
        let ledger = crate::ledger::Ledger::open(&data, 1).unwrap();
        ledger.observe(&started("agent-3"), 1);
        drop(ledger);
        // The node started again: agent-3 is interrupted, offered for Resume.
        let ledger = crate::ledger::Ledger::open(&data, 20).unwrap();
        assert!(ledger.get("agent-3").is_some_and(|e| e.interrupted()));
        let n = Forgetting::new("ok", bare_supervisor(), Vec::new(), ledger, dir);
        let (path, earlier) = n.files("agent-3");
        let id = AgentId::new("agent-3");
        n.ctx
            .chat
            .push_item(&id, &ChatItem::Text("not written yet".into()), 30);
        assert!(!n.ctx.chat.snapshot(&id).is_empty());

        let r = n.forget("agent-3");
        assert!(r.is_ok(), "{r:?}");
        assert!(!path.exists(), "the conversation is gone");
        assert!(!earlier.exists(), "the earlier session's too");
        assert!(n.ctx.chat.snapshot(&id).is_empty(), "the ring is empty");
        assert!(n.ledger.get("agent-3").is_none());
        assert!(n.ledger.interrupted().is_empty(), "no longer offered");
        let resume = execute(
            &n.ctx,
            &Cmd::AgentResume(v1::AgentResume {
                agent_id: "agent-3".into(),
                ..Default::default()
            }),
        );
        assert_eq!(
            resume.err().map(|e| e.code),
            Some(ErrorCode::AgentNotInterrupted)
        );
        // Longer than a batch interval: nothing writes the file again.
        std::thread::sleep(crate::transcript::BATCH_INTERVAL * 2);
        assert!(!path.exists(), "no later batch brings it back");
        // Forgetting it again, or an agent this node never knew, is fine and touches nothing.
        assert!(n.forget("agent-3").is_ok());
        assert!(n.forget("agent-77").is_ok());
    }

    /// ADR-0108: the node decides from its own state: an agent that runs as far as its ledger knows (whatever the hub thinks) is
    /// refused with `agent.running`, and nothing of it is touched.
    #[test]
    fn a_forget_of_an_agent_the_ledger_holds_as_running_is_refused_and_touches_nothing() {
        use agora_adapters::host::ChatItem;
        let dir = forget_dir("ledger-running");
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        ledger.observe(&started("agent-2"), 1);
        let n = Forgetting::new("lr", bare_supervisor(), Vec::new(), ledger, dir);
        let (path, earlier) = n.files("agent-2");
        let id = AgentId::new("agent-2");
        n.ctx
            .chat
            .push_item(&id, &ChatItem::Text("hello".into()), 2);
        let e = n.forget("agent-2").unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentRunning);
        assert!(path.exists() && earlier.exists());
        assert_eq!(n.ctx.chat.snapshot(&id).len(), 1);
        assert!(n.ledger.get("agent-2").is_some());
    }

    /// ADR-0108: an agent the supervisor runs is refused, its file kept; once it is stopped the forget goes through.
    #[test]
    fn a_forget_of_a_running_agent_is_refused_until_it_has_stopped() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("running");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let n = Forgetting::new(
            "run",
            sup,
            projects,
            crate::ledger::Ledger::in_memory(),
            dir,
        );
        let started = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "shell".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not a start");
        };
        let (path, _) = n.files(&s.agent_id);
        let e = n.forget(&s.agent_id).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentRunning);
        assert!(path.exists());
        n.ctx.sup().stop(&AgentId::new(&s.agent_id)).unwrap();
        let listed = || {
            let asked = execute(&n.ctx, &Cmd::AgentList(v1::AgentList::default())).unwrap();
            let Some(v1::command_ok::Result::AgentList(l)) = asked.result else {
                panic!("not a list");
            };
            let ids = l.agents.into_iter().map(|a| a.agent_id);
            ids.collect::<Vec<_>>()
        };
        assert_eq!(
            listed(),
            std::slice::from_ref(&s.agent_id),
            "closed, still listed"
        );
        assert!(n.forget(&s.agent_id).is_ok());
        assert!(!path.exists());
        // t-13839: gone from this machine's own list at once, not at the node's next start; and its id is not given out again.
        assert!(listed().is_empty());
        assert!(n.forget(&s.agent_id).is_ok(), "twice is fine");
        let again = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "shell".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(second)) = again.result else {
            panic!("not a start");
        };
        assert_ne!(second.agent_id, s.agent_id);
        n.ctx.sup().stop(&AgentId::new(&second.agent_id)).unwrap();
    }

    /// t-13839: an agent whose program ended by itself (it quit, or failed until the node gave up on it), in a terminal or as a chat
    /// agent, is let go as a stopped one is: removed, it is not on this machine's list any more.
    #[test]
    fn a_forgotten_agent_that_ended_by_itself_is_not_listed_any_more() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("self-ended");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy {
                max_restarts: 0,
                ..Default::default()
            },
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        let fake = serde_json::to_string(&crate::supervisor::fake_agent_bin::path()).unwrap();
        for (kind, how) in [
            (
                "quits",
                "[process]\nlaunch = [\"sh\", \"-c\", \"exit 0\"]".to_string(),
            ),
            (
                "fails",
                "[process]\nlaunch = [\"sh\", \"-c\", \"exit 3\"]".to_string(),
            ),
            (
                "chat",
                format!("[adapter]\ncommand = [{fake}, \"--adapter\"]"),
            ),
        ] {
            sup.register(
                agora_adapters::Manifest::parse(&format!(
                    "kind = \"{kind}\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n{how}\n"
                ))
                .unwrap(),
            );
        }
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let n = Forgetting::new(
            "self-ended",
            sup,
            projects,
            crate::ledger::Ledger::in_memory(),
            dir,
        );
        for (kind, last_word) in [
            ("quits", None),
            ("fails", None),
            ("chat", Some("exit")),
            ("chat", Some("crash")),
        ] {
            let started = execute(
                &n.ctx,
                &Cmd::AgentStart(v1::AgentStart {
                    kind: kind.into(),
                    ..Default::default()
                }),
            )
            .unwrap();
            let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
                panic!("not a start");
            };
            let id = AgentId::new(&s.agent_id);
            if let Some(text) = last_word {
                let asked = execute(
                    &n.ctx,
                    &Cmd::AgentPrompt(v1::AgentPrompt {
                        agent_id: s.agent_id.clone(),
                        text: text.into(),
                        attachment_ids: Vec::new(),
                    }),
                );
                assert!(asked.is_ok(), "{asked:?}");
            }
            let end = std::time::Instant::now() + Duration::from_secs(20);
            while n.ctx.sup().live(&id) {
                assert!(std::time::Instant::now() < end, "{kind} did not end");
                n.ctx.sup().tick(std::time::Instant::now());
                std::thread::sleep(Duration::from_millis(20));
            }
            let listed = || n.ctx.sup().list().iter().any(|v| v.id == id);
            assert!(listed(), "{kind} {last_word:?}: ended, still listed");
            let r = n.forget(&s.agent_id);
            assert!(r.is_ok(), "{kind} {last_word:?}: {r:?}");
            assert!(!listed(), "{kind} {last_word:?}: gone");
        }
    }

    #[test]
    fn f346_agent_start_sends_prompt_to_terminal() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("f346-start-prompt");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let n = Forgetting::new(
            "f346",
            sup,
            projects,
            crate::ledger::Ledger::in_memory(),
            dir.clone(),
        );
        let started = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "shell".into(),
                prompt: "echo f346-ok".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not a start");
        };
        let id = AgentId::new(&s.agent_id);
        // The prompt reached the program: its output is on the terminal (the shell echoes the line, then runs it).
        // A line typed before the shell showed its first prompt has the prompt in front of what it printed.
        let said = |screen: &str| {
            screen
                .lines()
                .any(|l| l.trim().trim_start_matches("$ ") == "f346-ok")
        };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let ran = loop {
            let screen = n
                .ctx
                .sup()
                .terminal(&id)
                .map(|t| t.snapshot().lines.join("\n"))
                .unwrap_or_default();
            if said(&screen) || std::time::Instant::now() > end {
                break screen;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert!(said(&ran), "the prompt never ran:\n{ran}");
        n.ctx.sup().stop(&id).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0108: a resume that read the agent's ledger entry before a forget dropped it is refused when it takes the supervisor's lock
    /// (`agent.not_interrupted`), so it never brings back an agent whose conversation the forget removed. The resume is held at the
    /// lock while the forget's ledger change is made (as `forget_agent` makes it, under that lock).
    #[test]
    fn a_resume_that_read_the_entry_before_a_forget_is_refused() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("race");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let project = git::discover_checkout(&repo).unwrap().project.to_string();
        let data = dir.join("data");
        let ledger = crate::ledger::Ledger::open(&data, 1).unwrap();
        ledger.observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-6".into(),
                project_id: project,
                node_id: "n".into(),
                worktree_id: repo.to_string_lossy().into_owned(),
                kind: "shell".into(),
                level: 1,
                ..Default::default()
            }),
            1,
        );
        drop(ledger);
        let ledger = crate::ledger::Ledger::open(&data, 20).unwrap();
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let n = Arc::new(Forgetting::new("race", sup, Vec::new(), ledger, dir));
        let held = n.ctx.supervisor.lock().unwrap();
        let resuming = {
            let n = Arc::clone(&n);
            // "Start again" (a new session), so no session of the kind's own is needed.
            std::thread::spawn(move || resume_agent(&n.ctx, "agent-6", true, false, false))
        };
        // Long enough for the resume to have read the entry and checked the folder, and to wait for the lock.
        std::thread::sleep(Duration::from_millis(1500));
        assert!(n.ledger.forget("agent-6"));
        drop(held);
        let r = resuming.join().unwrap();
        let running: Vec<AgentId> = n.ctx.sup().list().into_iter().map(|v| v.id).collect();
        for id in &running {
            let _ = n.ctx.sup().stop(id);
        }
        assert_eq!(
            r.err().map(|e| e.code),
            Some(ErrorCode::AgentNotInterrupted)
        );
        assert!(running.is_empty(), "nothing was brought back: {running:?}");
    }

    /// t-15523: an agent taken back at the session's end is never brought back by the node itself, neither by its own resume nor for
    /// mail; a person's Resume is not refused for the mark.
    #[test]
    fn an_agent_taken_back_at_the_session_end_is_resumed_only_by_a_person() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("session-end");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let project = git::discover_checkout(&repo).unwrap().project.to_string();
        let data = dir.join("data");
        let first = crate::ledger::Ledger::open(&data, 1).unwrap();
        first.observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-8".into(),
                project_id: project,
                node_id: "n".into(),
                worktree_id: repo.to_string_lossy().into_owned(),
                kind: "sh-agent".into(),
                level: 1,
                run_id: vec![8; 16],
                ..Default::default()
            }),
            1,
        );
        first.observe(
            &v1::event::Body::AgentExited(v1::AgentExited {
                agent_id: "agent-8".into(),
                ..Default::default()
            }),
            5_000,
        );
        assert_eq!(first.take_back_session_ends(8_000), ["agent-8"]);
        first.flush().unwrap();
        drop(first);
        // The next start: interrupted, its end taken back.
        let ledger = crate::ledger::Ledger::open(&data, 60_000).unwrap();
        assert!(ledger.get("agent-8").unwrap().interrupted());
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"sh-agent\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let n = Forgetting::new("session-end", sup, Vec::new(), ledger, dir.clone());
        let code = |r: Result<v1::AgentLaunchResult, Error>| r.err().map(|e| e.code);
        assert_eq!(
            code(resume_agent(&n.ctx, "agent-8", false, false, false)),
            Some(ErrorCode::AgentNotInterrupted),
            "the node's own resume"
        );
        assert_eq!(
            code(resume_agent(&n.ctx, "agent-8", false, false, true)),
            Some(ErrorCode::AgentNotInterrupted),
            "a resume for mail"
        );
        // A person's Resume gets past the mark: this kind keeps no session to continue, so what stops it is only that, as for any
        // interrupted agent without one (the person's Start again in the same folder is left).
        assert_eq!(
            code(resume_agent_by_person(&n.ctx, "agent-8", false)),
            Some(ErrorCode::AgentSessionMissing),
            "a person's Resume"
        );
        assert!(n.ctx.sup().list().is_empty());
    }

    /// t-6322 (ADR-0167 Amendment B): a resume for mail brings back an agent whose run ended by itself, in its folder, afresh when its
    /// kind has no session to continue; never one stopped on request, and a person's Resume still takes only an interrupted agent.
    #[test]
    fn a_resume_for_mail_brings_back_only_a_run_that_ended_by_itself() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("for-mail");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let project = git::discover_checkout(&repo).unwrap().project.to_string();
        let data = dir.join("data");
        let ledger = crate::ledger::Ledger::open(&data, 1).unwrap();
        for (id, code) in [
            ("agent-6", 0),
            ("agent-7", crate::ledger::STOPPED_ON_REQUEST),
        ] {
            ledger.observe(
                &v1::event::Body::AgentStarted(v1::AgentStarted {
                    agent_id: id.into(),
                    project_id: project.clone(),
                    node_id: "n".into(),
                    worktree_id: repo.to_string_lossy().into_owned(),
                    // t-11462: an agent kind, not the plain shell (a shell's end is never its own, so never resumed for mail).
                    kind: "sh-agent".into(),
                    level: 1,
                    run_id: vec![6; 16],
                    ..Default::default()
                }),
                1,
            );
            ledger.observe(
                &v1::event::Body::AgentExited(v1::AgentExited {
                    agent_id: id.into(),
                    exit_code: code,
                    ..Default::default()
                }),
                2,
            );
        }
        let mut sup = bare_supervisor();
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"sh-agent\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let n = Forgetting::new("for-mail", sup, Vec::new(), ledger, dir.clone());
        let code = |r: Result<v1::AgentLaunchResult, Error>| r.err().map(|e| e.code);
        assert_eq!(
            code(resume_agent(&n.ctx, "agent-6", false, false, false)),
            Some(ErrorCode::AgentNotInterrupted),
            "a person's Resume takes only an interrupted agent"
        );
        assert_eq!(
            code(resume_agent(&n.ctx, "agent-7", false, false, true)),
            Some(ErrorCode::AgentNotInterrupted),
            "stopped on request"
        );
        // ADR-0060 Amendment D: the ledger may not have its last state; only a person brings it back.
        let ledger = n.ctx.ledger().unwrap();
        ledger.mark_state_late("agent-6", true);
        assert_eq!(
            code(resume_agent(&n.ctx, "agent-6", false, false, true)),
            Some(ErrorCode::AgentNotInterrupted),
            "its last state could not be written"
        );
        ledger.mark_state_late("agent-6", false);
        let r = resume_agent(&n.ctx, "agent-6", false, false, true);
        let running: Vec<AgentId> = n.ctx.sup().list().into_iter().map(|v| v.id).collect();
        for id in &running {
            let _ = n.ctx.sup().stop(id);
        }
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(running, vec![AgentId::new("agent-6")]);
        // Amendment C (t-11374): a person's Restart takes an ended agent, stopped on request or ended by itself.
        assert_eq!(
            code(resume_agent_by_person(&n.ctx, "agent-7", false)),
            Some(ErrorCode::AgentSessionMissing),
            "stopped on request: no session id kept to continue, only Start again"
        );
        let r = resume_agent_by_person(&n.ctx, "agent-7", true);
        let by_person: Vec<AgentId> = n
            .ctx
            .sup()
            .list()
            .into_iter()
            .filter(|v| v.running)
            .map(|v| v.id)
            .collect();
        for id in &by_person {
            let _ = n.ctx.sup().stop(id);
        }
        assert!(
            r.is_ok(),
            "a person's Start again of a stopped agent: {r:?}"
        );
        assert_eq!(by_person, vec![AgentId::new("agent-7")]);
        assert_eq!(
            code(resume_agent_by_person(&n.ctx, "agent-9", true)),
            Some(ErrorCode::AgentNotInterrupted),
            "an agent the ledger never held"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-6322, review (agent-224, condition 1): a run that ended while this node ran is still held by the supervisor, ended; a resume
    /// for mail brings it back in place, and one that fails (here its kind's program is gone) leaves it listed as it was, ended.
    #[test]
    fn a_failed_resume_for_mail_leaves_the_ended_agent_listed() {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return;
        }
        let dir = forget_dir("for-mail-held");
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let manifest = |program: &str| {
            agora_adapters::Manifest::parse(&format!(
                "kind = \"sh-agent\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"{program}\"]\n"
            ))
            .unwrap()
        };
        let mut sup = bare_supervisor();
        sup.register(manifest("sh"));
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let n = Forgetting::new(
            "for-mail-held",
            sup,
            projects,
            crate::ledger::Ledger::in_memory(),
            dir.clone(),
        );
        let started = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "sh-agent".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not a start");
        };
        let id = AgentId::new(&s.agent_id);
        let view = |n: &Forgetting| n.ctx.sup().list().into_iter().find(|v| v.id == id);
        let first = view(&n).unwrap();
        // Its process ends; the supervisor holds it, ended. The ledger learns the run's own end (as the node's events would say it).
        n.ctx.sup().stop(&id).unwrap();
        let ended = view(&n).expect("held after its end");
        assert!(!ended.running);
        for body in [
            v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: s.agent_id.clone(),
                project_id: first.project.to_string(),
                node_id: "n".into(),
                worktree_id: first.worktree.to_string_lossy().into_owned(),
                kind: "sh-agent".into(),
                level: 1,
                run_id: vec![6; 16],
                ..Default::default()
            }),
            v1::event::Body::AgentExited(v1::AgentExited {
                agent_id: s.agent_id.clone(),
                exit_code: 0,
                ..Default::default()
            }),
        ] {
            n.ledger.observe(&body, 1);
        }
        // Its kind's program is gone: the resume fails, and the agent is still listed, ended.
        n.ctx
            .sup()
            .register(manifest("/nonexistent/agora-no-such-program-6322"));
        let r = resume_agent(&n.ctx, &s.agent_id, false, false, true);
        assert!(r.is_err(), "{r:?}");
        let after = view(&n).expect("still listed after the failed try");
        assert!(!after.running);
        // With its program back, the same resume brings it back in place.
        n.ctx.sup().register(manifest("sh"));
        let r = resume_agent(&n.ctx, &s.agent_id, false, false, true);
        let back = view(&n);
        let _ = n.ctx.sup().stop(&id);
        assert!(r.is_ok(), "{r:?}");
        assert!(back.is_some_and(|v| v.running));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0108: an id that is not a plain name is refused before anything is touched.
    #[test]
    fn a_forget_with_an_invalid_id_is_refused_and_touches_nothing() {
        let dir = forget_dir("invalid");
        let n = Forgetting::new(
            "inv",
            bare_supervisor(),
            Vec::new(),
            crate::ledger::Ledger::in_memory(),
            dir,
        );
        let (path, _) = n.files("x");
        for bad in ["", "../x", "a/b", "x.earlier", "x y"] {
            let e = n.forget(bad).unwrap_err();
            assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage, "{bad:?}");
        }
        assert!(path.exists());
    }

    /// ADR-0100 Amendment C: a crashing agent with a restart planned, its folder and the id it was started under. It prints a line that
    /// its own command does not contain, so finding that line anywhere means its output was written there.
    fn ended_rig(tag: &str, script: &str) -> Option<(Forgetting, AgentId)> {
        if !agora_platform::PTY_SUPPORTED || !sh_on_path() {
            return None;
        }
        let dir = forget_dir(tag);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let manifest = format!(
            "kind = \"ends\"\ndisplay_name = \"E\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", '''{script}''']\n"
        );
        let mut sup = bare_supervisor();
        sup.register(agora_adapters::Manifest::parse(&manifest).unwrap());
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let ledger = crate::ledger::Ledger::open(&dir.join("data"), 1).unwrap();
        let n = Forgetting::new(tag, sup, projects, ledger, dir);
        let started = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "ends".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not a start");
        };
        Some((n, AgentId::new(&s.agent_id)))
    }

    /// ADR-0210 section 4: a ledger file that another program holds for a moment (Windows) is waited for, for a while: then the agent is
    /// paused all the same. Held for longer, nobody is stopped and nothing is marked, and the whole pause waits only so long.
    #[test]
    fn a_pause_waits_a_moment_for_a_ledger_that_is_held() {
        let Some((n, id)) = ended_rig("pause-held", "sleep 600") else {
            return;
        };
        n.ledger.observe(&started(id.as_str()), 1);
        n.ledger.flush().unwrap();
        let file = n.dir.join("data").join(crate::ledger::LEDGER_DIR);
        let file = file.join(crate::ledger::LEDGER_FILE);
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let mark = mark_of("p1");
        let mut patience = super::pausing::Patience {
            each: Duration::from_millis(300),
            left: Duration::from_millis(400),
            held: |_| true,
        };
        let mut stop = || {
            let t = Instant::now();
            let row = super::pausing::stop_one(&n.ctx, id.as_str(), &mark, &mut patience);
            (row, t.elapsed())
        };
        let (first, took) = stop();
        assert_eq!(first, Some(crate::pause::Row::NotStopped));
        assert!(took >= Duration::from_millis(300), "{took:?}");
        let e = n.ledger.get(id.as_str()).unwrap();
        assert!(!e.stop_asked && e.pause.is_none() && n.ctx.sup().live(&id));
        let (second, _) = stop();
        assert_eq!(second, Some(crate::pause::Row::NotStopped));
        assert!(patience.left.is_zero(), "{:?}", patience.left);

        let free = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            std::fs::remove_dir(&file).unwrap();
        });
        patience.each = Duration::from_secs(20);
        patience.left = patience.each;
        super::pausing::stop_one(&n.ctx, id.as_str(), &mark, &mut patience);
        free.join().unwrap();
        assert!(!n.ctx.sup().live(&id));
    }

    fn mark_of(id: &str) -> crate::ledger::Pause {
        crate::ledger::Pause {
            id: id.into(),
            go_on: true,
            busy: false,
            boot: String::new(),
            code: String::new(),
        }
    }

    /// Holds the ledger's file open for `time`, as a backup or a scanner does: it may be read meanwhile, not replaced (share mode 1).
    #[cfg(windows)]
    fn hold_ledger(n: &Forgetting, time: Duration) -> std::thread::JoinHandle<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let file = n.dir.join("data").join(crate::ledger::LEDGER_DIR);
        let mut open = std::fs::OpenOptions::new();
        let held = open.read(true).share_mode(1);
        let held = held.open(file.join(crate::ledger::LEDGER_FILE)).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(time);
            drop(held);
        })
    }

    /// ADR-0210: Windows replaces no file another program holds. One held for a moment does not keep an agent out of the pause.
    #[cfg(windows)]
    #[test]
    fn a_ledger_held_for_a_moment_still_pauses_the_agent() {
        // Its own folder: the test above uses "pause-held", and the two run at the same time.
        let (n, id) = ended_rig("pause-held-moment", "sleep 600").expect("sh is on PATH");
        n.ledger.observe(&started(id.as_str()), 1);
        n.ledger.flush().unwrap();
        let held = hold_ledger(&n, Duration::from_millis(100));
        let row = super::pausing::stop_one(
            &n.ctx,
            id.as_str(),
            &mark_of("p1"),
            &mut super::pausing::Patience::default(),
        );
        held.join().unwrap();
        assert_ne!(row, Some(crate::pause::Row::NotStopped));
        assert!(!n.ctx.sup().live(&id));
    }

    /// ADR-0210: a helper that could not be stopped keeps the agent that started it running too. The helper here is in the ledger only,
    /// so its stop fails on every system.
    #[test]
    fn a_helper_that_is_not_stopped_keeps_its_parent_running() {
        use crate::pause::{Pause, Row, Running, Seen, Turn};
        struct NoMail;
        impl crate::pause_run::Mail for NoMail {
            fn tell(&self, _: &crate::pause_run::Person, _: &AgentId, _: &str) -> Option<String> {
                None
            }
            fn unread(&self, _: &AgentId, _: &str) -> bool {
                false
            }
            fn take_back(&self, _: &AgentId, _: &str) -> bool {
                false
            }
        }
        let Some((n, id)) = ended_rig("pause-parent", "sleep 600") else {
            return;
        };
        let helper = "agent-99";
        n.ledger.observe(&started(id.as_str()), 1);
        n.ledger.observe(&started(helper), 1);
        n.ctx.sup().set_parent(&AgentId::new(helper), &id);
        let seen = |parent: Option<&str>| Running {
            project: "p".into(),
            seen: Seen {
                turn: Turn::Ended,
                asks: false,
                queued: false,
                told: false,
                parent: parent.map(str::to_string),
            },
        };
        let agents: std::collections::BTreeMap<_, _> = [
            (id.as_str().to_string(), seen(None)),
            (helper.to_string(), seen(Some(id.as_str()))),
        ]
        .into();
        let run = crate::pause_run::PauseRun::default();
        let ask = crate::pause_run::Ask {
            id: "p1".into(),
            scope: None,
            by: crate::pause_run::Person {
                id: "person:p".into(),
                name: "P".into(),
            },
            text: String::new(),
            off_text: String::new(),
            wait: Duration::from_secs(300),
            go_on: true,
        };
        let now = Instant::now();
        assert_eq!(run.open(ask, now), Ok(true));
        run.look(agents.clone(), &NoMail, |_, _| false, now);
        run.change("p1", Pause::stop_now).unwrap();
        run.look(agents, &NoMail, |_, _| false, now);
        let stops = run.take_stops();
        assert_eq!(stops.len(), 1);
        super::pausing::stop_all(&n.ctx, &run, &stops[0]);
        assert!(n.ctx.sup().live(&id), "its helper runs on, so it does too");
        let rows = run.rows("p1");
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|(_, r)| *r == Row::NotStopped), "{rows:?}");
        assert!(!n.ledger.get(id.as_str()).unwrap().stop_asked);
    }

    /// ADR-0210 section 4: an agent is stopped only once the disk says that it was paused; otherwise it runs on.
    #[test]
    fn a_pause_that_cannot_be_written_down_stops_nobody() {
        let Some((n, id)) = ended_rig("pause-disk", "sleep 600") else {
            return;
        };
        n.ledger.observe(&started(id.as_str()), 1);
        n.ledger.flush().unwrap();
        let file = n.dir.join("data").join(crate::ledger::LEDGER_DIR);
        let file = file.join(crate::ledger::LEDGER_FILE);
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let mark = mark_of("p1");
        let stop = || {
            super::pausing::stop_one(
                &n.ctx,
                id.as_str(),
                &mark,
                &mut super::pausing::Patience::default(),
            )
        };
        assert_eq!(stop(), Some(crate::pause::Row::NotStopped));
        assert!(n.ctx.sup().live(&id));
        assert!(!n.ledger.get(id.as_str()).unwrap().stop_asked);
        std::fs::remove_dir(&file).unwrap();
        stop();
        assert!(!n.ctx.sup().live(&id));
        // Already stopped: nothing to say of it.
        assert_eq!(
            super::pausing::stop_one(
                &n.ctx,
                "agent-0",
                &mark,
                &mut super::pausing::Patience::default()
            ),
            None
        );
        // Its stop fails: it is said, and no later start ends it for a mark left behind.
        n.ledger.observe(&started("agent-99"), 1);
        let failed = super::pausing::stop_one(
            &n.ctx,
            "agent-99",
            &mark,
            &mut super::pausing::Patience::default(),
        );
        assert_eq!(failed, Some(crate::pause::Row::NotStopped));
        let e = n.ledger.get("agent-99").unwrap();
        assert!(!e.stop_asked && e.pause.is_none(), "{e:?}");
    }

    fn watch_of(id: &AgentId, history_lines: u32) -> v1::TerminalSubscribe {
        v1::TerminalSubscribe {
            terminal_id: terminal_id_of(id),
            history_lines,
            ..Default::default()
        }
    }

    fn shows(s: &Subscribed, text: &str) -> bool {
        s.history
            .iter()
            .chain([&s.snap.to_ansi()])
            .any(|b| String::from_utf8_lossy(b).contains(text))
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// ADR-0100 Amendment C: an agent a person stops leaves its history and last screen to a window opened afterwards, with the exit.
    /// Keys and sizes are refused as before, nothing of it is in any file of the node, and it goes when the agent is removed.
    #[test]
    fn a_stopped_agents_last_screen_is_shown_until_it_is_removed_and_never_written() {
        let script =
            "i=1; while [ $i -le 60 ]; do echo said-$((i+7000)); i=$((i+1)); done; exec cat";
        let Some((n, id)) = ended_rig("ended-stop", script) else {
            return;
        };
        until("the output", || {
            subscribe(&n.ctx, &watch_of(&id, 0), 3).is_ok_and(|s| shows(&s, "said-7060"))
        });
        execute(
            &n.ctx,
            &Cmd::AgentStop(v1::AgentStop {
                agent_id: id.as_str().into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let s = subscribe(&n.ctx, &watch_of(&id, 2000), 3).unwrap();
        assert!(!s.history.is_empty() && shows(&s, "said-7001") && shows(&s, "said-7060"));
        until("the exit", || {
            matches!(
                s.sub.recv_timeout(Duration::ZERO),
                Ok(Output::Exited(_)) | Err(RecvTimeoutError::Disconnected)
            )
        });
        let screen = subscribe(&n.ctx, &watch_of(&id, 0), 3).unwrap();
        assert!(screen.history.is_empty() && !shows(&screen, "said-7001"));
        for cmd in [
            Cmd::TerminalInput(v1::TerminalInput {
                terminal_id: terminal_id_of(&id),
                data: b"x".to_vec(),
            }),
            Cmd::TerminalResize(v1::TerminalResize {
                terminal_id: terminal_id_of(&id),
                cols: 90,
                rows: 30,
            }),
        ] {
            assert_eq!(
                execute(&n.ctx, &cmd).unwrap_err().code,
                ErrorCode::AgentNotFound
            );
        }
        // Every file under the node's folders, read whole; a file that does hold a line is found.
        let holding = || {
            let (mut dirs, mut found) = (vec![n.dir.clone()], Vec::new());
            while let Some(d) = dirs.pop() {
                for e in std::fs::read_dir(d).unwrap().flatten() {
                    if e.file_type().unwrap().is_dir() {
                        dirs.push(e.path());
                    } else if std::fs::read(e.path())
                        .is_ok_and(|b| b.windows(8).any(|w| w == b"said-706"))
                    {
                        found.push(e.path());
                    }
                }
            }
            found
        };
        assert_eq!(holding(), Vec::<PathBuf>::new());
        let planted = n.dir.join("data").join("planted.log");
        std::fs::write(&planted, s.snap.to_ansi()).unwrap();
        assert_eq!(holding(), [planted]);
        n.forget(id.as_str()).unwrap();
        assert_eq!(
            subscribe(&n.ctx, &watch_of(&id, 0), 3)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::AgentNotFound)
        );
    }

    /// ADR-0100 Amendment C: while a crashed agent waits for its restart a window is told what it was always told; a Stop pressed in
    /// that wait shows what the crash left.
    #[test]
    fn a_crashed_agents_last_screen_is_shown_once_its_restart_is_called_off() {
        let Some((n, id)) = ended_rig("ended-crash", "echo broke-$((40+2)); exit 3") else {
            return;
        };
        until("the crash", || {
            n.ctx
                .sup()
                .tick(Instant::now())
                .iter()
                .any(|e| matches!(e, SupervisorEvent::Restarting { .. }))
        });
        assert_eq!(
            subscribe(&n.ctx, &watch_of(&id, 0), 3)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::AgentNotFound)
        );
        execute(
            &n.ctx,
            &Cmd::AgentStop(v1::AgentStop {
                agent_id: id.as_str().into(),
                ..Default::default()
            }),
        )
        .unwrap();
        n.ctx.sup().tick(Instant::now());
        let s = subscribe(&n.ctx, &watch_of(&id, 0), 3).unwrap();
        assert!(shows(&s, "broke-42"));
        assert_eq!(s.snap.exit.and_then(|e| e.code), Some(3));
    }

    /// F1500: a subscriber that fell behind a process that crashed is resynced from that process's terminal, never repainted with the
    /// screen of the process the restart started since. The crashed terminal is let go with the last copy of its screen (ADR-0100
    /// Amendment C, `agora-ended-screen`); from then on the subscriber gets the unknown exit.
    ///
    /// The lag is made by output the subscribers never read. On Unix a 6 MB flood does it; through ConPTY that flood took minutes on a
    /// Windows runner (#1176), but a pseudoconsole hands its output over in many small chunks, so a few seconds of output fill the
    /// subscriber queue there.
    #[test]
    fn a_lagged_subscriber_of_a_crashed_process_is_never_repainted_with_the_restarted_one() {
        if let Some(frames) = relayed_after_a_restart("f1500", false) {
            assert_eq!(
                frames, "snapshot, resize, exit(-2147483648)",
                "nothing of the next process"
            );
        }
    }

    /// t-15652: the same while something still holds the crashed terminal (the copy of its screen takes a moment, longer on a busy
    /// machine; CI met it): its own last screen and its own exit, and nothing of the next process either.
    #[test]
    fn a_lagged_subscriber_of_a_crashed_process_still_held_gets_that_ones_screen_and_exit() {
        if let Some(frames) = relayed_after_a_restart("f1500h", true) {
            assert_eq!(
                frames, "snapshot, resize, snapshot, resize, exit(3)",
                "the crashed process's own end"
            );
        }
    }

    /// The frames a subscriber that fell behind a crashed process is sent once the next process runs. `held`: the crashed terminal is
    /// held until then; otherwise the node has let it go, which is waited for. `None` where the platform has no terminals.
    fn relayed_after_a_restart(name: &str, held: bool) -> Option<String> {
        if !agora_platform::PTY_SUPPORTED
            || !agora_platform::LOCAL_SOCKETS_SUPPORTED
            || !sh_on_path()
        {
            return None;
        }
        let dir = forget_dir(name);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        // Quoted and with forward slashes, so `sh` reads the same folder on every platform.
        let d = format!("'{}'", dir.to_string_lossy().replace('\\', "/"));
        // First run: waits for `go`, floods (more than 256 chunks, so a subscriber that reads nothing lags), then crashes. The
        // restarted run prints a marker and stays. Unix: 6 MB, in chunks of at most 16 KiB. Windows: 8 s of output, since the
        // pseudoconsole sends what changed on its screen tens of times a second.
        let flood = if std::env::consts::OS == "windows" {
            "timeout 8 yes 0123456789abcdef"
        } else {
            "yes 0123456789abcdef | head -c 6000000"
        };
        let script = format!(
            "if [ -f {d}/second ]; then echo NEWPROC; exec cat; fi; : > {d}/second; \
             until [ -f {d}/go ]; do sleep 0.02; done; {flood}; exit 3"
        );
        let manifest = format!(
            "kind = \"crashy\"\ndisplay_name = \"C\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", '''{script}''']\n"
        );
        let mut sup = bare_supervisor();
        sup.register(agora_adapters::Manifest::parse(&manifest).unwrap());
        let projects = vec![ProjectEntry {
            id: "p".into(),
            name: "proj".into(),
            root: repo,
        }];
        let n = Forgetting::new(
            name,
            sup,
            projects,
            crate::ledger::Ledger::in_memory(),
            dir.clone(),
        );
        let started = execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                kind: "crashy".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(s)) = started.result else {
            panic!("not a start");
        };
        let id = AgentId::new(&s.agent_id);
        let req = v1::TerminalSubscribe {
            terminal_id: terminal_id_of(&id),
            ..Default::default()
        };
        // Two subscribers of the first process, neither reading: one relayed before the restart, one after it.
        let control = subscribe(&n.ctx, &req, 3).unwrap();
        let case = subscribe(&n.ctx, &req, 5).unwrap();
        let hold = held.then(|| n.ctx.sup().terminal(&id).unwrap().watch());
        std::fs::write(dir.join("go"), b"").unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let ev = n.ctx.sup().tick(Instant::now());
            if ev
                .iter()
                .any(|e| matches!(e, SupervisorEvent::Exited { .. }))
            {
                break;
            }
            assert!(Instant::now() < deadline, "the first process never ended");
            std::thread::sleep(Duration::from_millis(10));
        }

        // Runs `pump` for one subscription on this thread and returns the frames it wrote.
        let relay = |s: &Subscribed, stream: u32| -> Vec<Frame> {
            // The case needs a subscriber that fell behind: say so instead of relaying (and blocking on) a queue that did not
            // overflow on this platform. Looking does not take the lag away.
            assert_eq!(
                s.sub.recv_timeout(Duration::ZERO),
                Ok(Output::Lagged),
                "the subscriber did not fall behind"
            );
            let sock = dir.join(format!("p{stream}.sock"));
            let listener = local_listen(&sock).unwrap();
            let mut client = local_connect(&sock).unwrap();
            let served = listener.accept().unwrap();
            let writer: SharedWriter = Arc::new(Mutex::new(served));
            let (alive, stop) = (AtomicBool::new(true), AtomicBool::new(false));
            pump(&writer, stream, Vec::new(), &s.snap, &s.sub, &alive, &stop);
            let _ = writer.lock().map(|w| w.shutdown());
            drop(writer);
            let mut bytes = Vec::new();
            let _ = client.read_to_end(&mut bytes);
            let mut dec = Decoder::new(DEFAULT_MAX_PAYLOAD);
            dec.push(&bytes);
            let mut frames = Vec::new();
            while let Ok(Some(f)) = dec.next_frame() {
                frames.push(f);
            }
            frames
        };
        let has = |p: &[u8], m: &[u8]| p.windows(m.len()).any(|w| w == m);
        let describe = |frames: &[Frame]| -> String {
            frames
                .iter()
                .map(|f| match f.kind {
                    KIND_TERM_SNAPSHOT if has(&f.payload, b"NEWPROC") => {
                        "snapshot(next process)".to_string()
                    }
                    KIND_TERM_SNAPSHOT => "snapshot".to_string(),
                    KIND_TERM_RESIZE => "resize".to_string(),
                    KIND_TERM_DATA => "data".to_string(),
                    KIND_TERM_EXIT => format!(
                        "exit({})",
                        i32::from_le_bytes(f.payload[..4].try_into().unwrap())
                    ),
                    k => format!("kind{k}"),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };

        // Lagged, its terminal ended and not restarted yet: the unknown exit, nothing of another process.
        let frames = relay(&control, 3);
        let ok = frames.last().is_some_and(|f| f.kind == KIND_TERM_EXIT)
            && !frames.iter().any(|f| has(&f.payload, b"NEWPROC"));
        assert!(ok, "{}", describe(&frames));

        // The restart starts the next process (its screen shows the marker) before this subscriber is relayed.
        // A program that ended at once in a scope of its own starts again only after the check of the scopes (2 s at most).
        while agora_platform::own_scopes_checked_again() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let ev = n.ctx.sup().tick(Instant::now() + Duration::from_secs(3600));
        assert!(
            ev.iter()
                .any(|e| matches!(e, SupervisorEvent::Started { .. })),
            "no restart: {ev:?}"
        );
        let deadline = Instant::now() + Duration::from_secs(30);
        while !n
            .ctx
            .sup()
            .terminal(&id)
            .is_some_and(|h| h.snapshot().lines.iter().any(|l| l.contains("NEWPROC")))
        {
            assert!(
                Instant::now() < deadline,
                "the restarted process printed nothing"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // Nothing of the node keeps the crashed terminal for longer than the copy of its screen takes.
        let deadline = Instant::now() + Duration::from_secs(30);
        while !held && !case.sub.terminal_gone() {
            assert!(
                Instant::now() < deadline,
                "the crashed terminal is still held"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let frames = relay(&case, 5);
        drop(hold);
        let _ = n.ctx.sup().stop(&id);
        Some(describe(&frames))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(in crate::control) mod accept_tests {
    use super::*;

    std::thread_local! {
        // Taken on the thread that calls start, so other tests' listeners are never observed.
        static NEXT_WAIT: std::cell::RefCell<Option<std::sync::mpsc::Sender<WaitEvent>>> = const { std::cell::RefCell::new(None) };
    }

    enum WaitEvent {
        Waiting { with_stop: bool },
        Returned { connected: bool },
    }

    pub(in crate::control) struct ObservedListener {
        inner: agora_platform::LocalListener,
        waiting: Option<std::sync::mpsc::Sender<WaitEvent>>,
    }

    impl std::ops::Deref for ObservedListener {
        type Target = agora_platform::LocalListener;

        fn deref(&self) -> &Self::Target {
            &self.inner
        }
    }

    pub(in crate::control) fn observed_listen(path: &Path) -> io::Result<ObservedListener> {
        Ok(ObservedListener {
            inner: agora_platform::local_listen(path)?,
            waiting: NEXT_WAIT.with(|next| next.borrow_mut().take()),
        })
    }

    impl ObservedListener {
        pub(in crate::control) fn accept_until_stop(
            &self,
            timeout: Duration,
            stop: &agora_platform::LocalAcceptStop,
        ) -> io::Result<Option<LocalStream>> {
            if let Some(waiting) = &self.waiting {
                let _ = waiting.send(WaitEvent::Waiting { with_stop: true });
            }
            let result = self.inner.accept_until_stop(timeout, stop);
            self.returned(&result);
            result
        }

        pub(in crate::control) fn accept_timeout(
            &self,
            timeout: Duration,
        ) -> io::Result<Option<LocalStream>> {
            if let Some(waiting) = &self.waiting {
                let _ = waiting.send(WaitEvent::Waiting { with_stop: false });
            }
            let result = self.inner.accept_timeout(timeout);
            self.returned(&result);
            result
        }

        fn returned(&self, result: &io::Result<Option<LocalStream>>) {
            if let Some(waiting) = &self.waiting {
                let _ = waiting.send(WaitEvent::Returned {
                    connected: matches!(result, Ok(Some(_))),
                });
            }
        }
    }

    fn server(name: &str) -> (ControlServer, PathBuf) {
        // Short: Unix socket paths are limited to about 100 bytes.
        let dir = std::env::temp_dir().join(format!("agora-ctl-acc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            Vec::new(),
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        (ControlServer::start(&sock, ctx).unwrap(), dir)
    }

    fn list(c: &mut Client) {
        let r = c
            .call(Cmd::ProjectList(v1::ProjectList::default()))
            .unwrap();
        assert!(r.is_ok(), "{r:?}");
    }

    fn p95(mut v: Vec<Duration>) -> Duration {
        v.sort();
        v[(v.len() * 95).div_ceil(100) - 1]
    }

    #[test]
    fn a_new_connection_is_served_without_waiting_for_a_poll() {
        // #958: after an empty try the old loop slept before trying again. Observe the real listener's readiness wait before opening
        // the connection: that connection must wake the wait and get an answer. No polling turn or elapsed-time margin is involved.
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let (waiting, waits) = std::sync::mpsc::channel();
        NEXT_WAIT.with(|next| *next.borrow_mut() = Some(waiting));
        let (server, dir) = server("new");
        if server.accept_stop.is_none() {
            // The fallback's short timeout may expire before this test thread runs again; this order proof covers the signal road.
            eprintln!("SKIP accept order: no stop signal; the POLL readiness-timeout fallback is not covered here");
            drop(server);
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let sock = server.path().to_path_buf();
        // A watchdog for a missing event, not a latency requirement. A polling loop never sends this event.
        let with_stop = match waits
            .recv_timeout(Duration::from_secs(30))
            .expect("the accept loop did not enter a readiness wait")
        {
            WaitEvent::Waiting { with_stop } => with_stop,
            WaitEvent::Returned { .. } => panic!("the wait returned before it began"),
        };
        // This order proof covers the stop-signal road, whose idle wait has no short polling timeout.
        assert_eq!(with_stop, server.accept_stop.is_some());
        eprintln!(
            "accept readiness road: {}",
            if with_stop {
                "stop signal"
            } else {
                "timeout fallback"
            }
        );
        let mut client = Client::connect(&sock).unwrap();
        assert!(
            matches!(
                waits
                    .recv_timeout(Duration::from_secs(90))
                    .expect("the accept wait did not return"),
                WaitEvent::Returned { connected: true }
            ),
            "the same wait did not return the new connection"
        );
        list(&mut client);
        drop(client);
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_the_server_ends_its_accept_thread_at_once() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let mut took = Vec::new();
        for round in 0..10 {
            let (server, dir) = server(&format!("stop{round}"));
            let sock = server.path().to_path_buf();
            list(&mut Client::connect(&sock).unwrap());
            let t = Instant::now();
            drop(server);
            took.push(t.elapsed());
            // The thread has ended and dropped the listener: nothing answers any more.
            assert!(
                Client::connect(&sock).is_err(),
                "a stopped server still accepts"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
        // Woken rather than waiting out the poll (that took 0-100 ms, about 50 ms in the middle; woken it is under a millisecond
        // here). Generous for a loaded runner.
        let mut sorted = took.clone();
        sorted.sort();
        assert!(
            sorted[sorted.len() / 2] < Duration::from_millis(50),
            "{took:?}"
        );
        assert!(p95(took.clone()) < Duration::from_secs(2), "{took:?}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod answer_size_tests {
    use super::*;

    fn code_of(r: &v1::CommandResponse) -> (String, Vec<(String, String)>) {
        match &r.result {
            Some(Res::Err(e)) => (
                e.code.clone(),
                e.params
                    .iter()
                    .map(|(k, v)| (k.clone(), format!("{v:?}")))
                    .collect(),
            ),
            other => panic!("not an error: {other:?}"),
        }
    }

    #[test]
    fn an_answer_above_the_frame_limit_is_refused_not_dropped() {
        // Audit F1680: an answer that encodes above the frame limit could not be written, the write's error was dropped and the
        // request got no answer at all (a `files.list` of a big folder; `Client::call` then waits for good). Gated by order: a
        // connection's requests are served one after the other, so the small request's answer must come after the big one's.
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: "p".into(),
                // The project list answer is then above the 1 MiB frame limit.
                name: "n".repeat(DEFAULT_MAX_PAYLOAD + 1),
                root: dir.clone(),
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        let server = ControlServer::start(&sock, ctx).unwrap();
        let mut c = Client::connect(&sock).unwrap();
        let w = c.writer().unwrap();
        w.send(Cmd::ProjectList(v1::ProjectList {})).unwrap();
        w.send(Cmd::AgentList(v1::AgentList::default())).unwrap();
        let mut order = Vec::new();
        let mut big = None;
        while order.last().map(String::as_str) != Some("1000001") {
            let f = c
                .read_frame(Some(Duration::from_secs(60)))
                .unwrap()
                .expect("no answer to agent.list");
            if f.stream_id == STREAM_COMMANDS && f.kind == KIND_RESPONSE {
                let r = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
                if r.request_id == "1000000" {
                    big = Some(r.clone());
                }
                order.push(r.request_id);
            }
        }
        assert_eq!(order, ["1000000", "1000001"], "the big answer was dropped");
        let (code, params) = code_of(&big.unwrap());
        assert_eq!(code, "node.resource_limit");
        assert!(
            params
                .iter()
                .any(|(k, v)| k == "resource" && v.contains("response")),
            "{params:?}"
        );
        // With an idempotency key: the refusal is what is stored, and a retry gets it too (addressed to the retry).
        for id in ["7", "8"] {
            let r = c
                .request(
                    &v1::CommandRequest {
                        request_id: id.into(),
                        idempotency_key: "k".into(),
                        command: Some(Cmd::ProjectList(v1::ProjectList {})),
                        target_node: String::new(),
                    },
                    Duration::from_secs(60),
                )
                .unwrap();
            assert_eq!(r.request_id, id);
            assert_eq!(code_of(&r).0, "node.resource_limit");
        }
        drop(c);
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f397_is_git_dir_case_insensitive() {
        assert!(is_git_dir(".git/config"));
        assert!(is_git_dir(".GIT/HEAD"));
        assert!(is_git_dir("sub/.Git/config"));
        assert!(!is_git_dir("src/main.rs"));
        // The spellings Windows opens the same folder by (review of round 10): trailing dots and spaces, and a stream.
        assert!(is_git_dir("sub/.git./config"));
        assert!(is_git_dir("sub/.git /config"));
        assert!(is_git_dir(".git::$INDEX_ALLOCATION/config"));
        assert!(is_git_dir(".GIT. ./HEAD"));
        assert!(!is_git_dir(".github/workflows/ci.yml"));
        assert!(!is_git_dir(".gitignore"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod prompt_line_tests {
    use super::idempotency_tests::{agent_of, git, sh_on_path};
    use super::*;

    /// `lines` lines of 100 bytes: even a terminal in line mode keeps them (Linux drops the excess of one endless line rather than
    /// wait). 2000 of them (200 KB) are past Linux's 4 KiB line buffer and 64 KiB of pty buffers and macOS's 1 KiB.
    fn lines(lines: usize) -> String {
        format!("{}\n", "x".repeat(99)).repeat(lines)
    }

    /// The follow-up "Long prompts written on a shared thread" (review of 94d663035): a start's prompt and a person's prompt for a
    /// terminal agent were written on the window's call, which waited until the program read them. Now both go on the terminal's input
    /// line: into a program that never reads, the start call answers at once and a prompt call within its few seconds, and the node still
    /// answers. The line is bounded (agora-ac's review of 06f588351): a prompt that would take it past 256 KiB not yet taken is refused at
    /// once (`agent.queue_full`), with nothing queued. One that fits waits its turn; not typed by then, it is taken off the line and its
    /// sender hears so (t-17908). Windows' console host takes input that the program does not read, so a write there ends by itself:
    /// only that no call waits is asked there, and that a refusal is one of these.
    #[test]
    fn a_prompt_into_a_program_that_does_not_read_never_holds_the_start_or_the_prompt_call() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
            return;
        }
        if !sh_on_path() {
            crate::log_line!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-deaf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        // Shows a prompt and never reads its input.
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"deaf\"\ndisplay_name = \"D\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", \"printf 'ready> '; exec sleep 600\"]\n",
            )
            .unwrap(),
        );
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: "p".into(),
                name: "proj".into(),
                root: repo,
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        let server = ControlServer::start(&sock, Arc::clone(&ctx)).unwrap();
        let stop_all = || {
            let ids: Vec<AgentId> = ctx.sup().list().into_iter().map(|v| v.id).collect();
            for id in ids {
                let _ = ctx.sup().stop(&id);
            }
        };
        // Each call on a thread of its own, so a call that waits for the program fails the test instead of holding it for 600 s.
        let call = |cmd: Cmd| {
            let sock = sock.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let at = Instant::now();
                let r = Client::connect(&sock).and_then(|mut c| c.call(cmd));
                let _ = tx.send((at.elapsed(), r));
            });
            rx.recv_timeout(Duration::from_secs(20))
        };
        let Ok((_, started)) = call(Cmd::AgentStart(v1::AgentStart {
            kind: "deaf".into(),
            prompt: lines(2000),
            ..Default::default()
        })) else {
            stop_all();
            panic!("the start call waited on a program that does not read");
        };
        let id = agent_of(started);
        let prompt = |text: String| {
            let Ok((took, answer)) = call(Cmd::AgentPrompt(v1::AgentPrompt {
                attachment_ids: Vec::new(),
                agent_id: id.clone(),
                text,
            })) else {
                stop_all();
                panic!("a prompt call waited on a program that does not read");
            };
            assert!(took < Duration::from_secs(5), "a prompt took {took:?}");
            answer.unwrap()
        };
        // 200 KB held by the start, 40 KB more fit, and are given back with the refusal: twice 40 KB would pass 256 KiB.
        for _ in 0..2 {
            let waits = match prompt(lines(400)) {
                Ok(_) if cfg!(windows) => continue,
                answer => answer.unwrap_err(),
            };
            assert_eq!(waits.code, "agent.blocked", "{waits:?}");
            let reason = format!("{:?}", waits.params.get("reason"));
            assert!(
                reason.contains("not_ready") || cfg!(windows) && reason.contains("typed"),
                "{waits:?}"
            );
        }
        match prompt(lines(700)) {
            Ok(_) if cfg!(windows) => {}
            // Windows' console host keeps the earlier prompts' text in the box of a program that never reads, as for the two above.
            Err(typed)
                if cfg!(windows)
                    && typed.code == "agent.blocked"
                    && format!("{:?}", typed.params.get("reason")).contains("typed") => {}
            answer => {
                let full = answer.unwrap_err();
                assert_eq!(full.code, "agent.queue_full", "{full:?}");
            }
        }
        // The node is not held either: it lists its agents at once.
        let Ok((took, listed)) = call(Cmd::AgentList(v1::AgentList::default())) else {
            stop_all();
            panic!("the node stopped answering");
        };
        assert!(matches!(listed, Ok(Ok(_))), "{listed:?}");
        assert!(took < Duration::from_secs(5), "the list took {took:?}");
        // An agent that ends while a prompt waits its turn is said to be gone, not to have got it.
        let gone = std::thread::scope(|s| {
            let asked = s.spawn(|| prompt(lines(400)));
            std::thread::sleep(Duration::from_millis(500));
            let _ = ctx.sup().stop(&AgentId::new(&id));
            asked.join().unwrap()
        });
        match gone {
            Ok(_) if cfg!(windows) => {}
            gone => assert_eq!(gone.unwrap_err().code, "agent.not_found"),
        }
        stop_all();
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn local_review_routing_checks_the_grant_and_the_persisted_task_revision() {
    use crate::approvals::{NodeApprovals, Verifier};
    use crate::grants::{Grants, SignedCommands};
    use agora_mesh::broker::{AgentInfo, Limits};
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    struct Unused;
    impl Verifier for Unused {
        fn verify(&self, _: &str, _: &[u8], _: &[u8]) -> bool {
            false
        }
    }

    let dir = std::env::temp_dir().join(format!("agora-local-review-route-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let node = "n";
    let project = "p";
    let agent = AgentId::new("a");
    let mesh =
        Arc::new(crate::mesh_server::MeshServer::new(&dir.join("m"), Limits::default()).unwrap());
    let task = {
        let mesh = mesh.mesh();
        let mut mesh = mesh.lock().unwrap();
        mesh.enable_review(project);
        mesh.register(AgentInfo {
            id: agent.clone(),
            kind: "fixture".into(),
            node: node.into(),
            project: project.into(),
            label: "A".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        let task = mesh.task_create(&agent, "Check", "", &[]).unwrap();
        mesh.task_claim(&agent, task.as_str()).unwrap();
        mesh.task_complete_with_refs(&agent, task.as_str(), "Checked", &["proof".into()], 50)
            .unwrap();
        task.as_str().to_owned()
    };
    mesh.open_local_boards(&dir, node, &[project.into(), "q".into()].into());
    let rng = SystemRandom::new();
    let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
    let private = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
    let key = EcdsaKeyPair::from_pkcs8(algorithm, private.as_ref(), &rng).unwrap();
    let trust = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
    crate::device_trust::confirm(&trust, "owner", key.public_key().as_ref(), true).unwrap();
    let approvals = Arc::new(NodeApprovals::new(node, Box::new(Unused)));
    let context = |policy| {
        let grants = Arc::new(
            Grants::new(node, Arc::clone(&approvals), SignedCommands(policy))
                .with_owner_file(trust.clone()),
        );
        ControlContext::new(
            Arc::new(Mutex::new(Supervisor::new(
                crate::supervisor::SupervisorConfig {
                    node: agora_core::NodeId::new(node),
                    restart: crate::supervisor::RestartPolicy::default(),
                    terminal: crate::terminal::TerminalOptions::default(),
                    limits: crate::supervisor::NodeLimits::default(),
                },
            ))),
            Vec::new(),
            dir.join("worktrees"),
            node.into(),
            None,
            Some(Arc::clone(&mesh)),
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_local_review_grants(grants)
    };
    let decide = |project: &str, revision, nonce: u64| {
        let mut request = v1::LocalTaskReviewDecide {
            project_id: project.into(),
            task_id: task.clone(),
            report_revision: revision,
            decision: v1::TaskReviewDecision::Accept as i32,
            authorization: Some(v1::DirectoryAuthorization {
                device_id: "owner".into(),
                nonce: format!("{nonce:032x}"),
                expires_at_ms: crate::grants::now_ms().saturating_add(60_000),
                signature: Vec::new(),
            }),
            return_note: String::new(),
        };
        let message = agora_protocol::local_review::signed_message(node, &request).unwrap();
        request.authorization.as_mut().unwrap().signature =
            key.sign(&rng, &message).unwrap().as_ref().to_vec();
        Cmd::LocalTaskReviewDecide(request)
    };
    let guarded = context(vec!["board.local_review.decide".into()]);
    assert_eq!(
        execute::execute(&guarded, &decide(project, 1, 1))
            .unwrap_err()
            .code,
        ErrorCode::ApprovalGrantRequired
    );
    let ctx = context(Vec::new());
    // Amendment E: words put in after the person signed are refused with their decision, before its nonce is spent (the next call uses it).
    let Cmd::LocalTaskReviewDecide(mut words) = decide("q", 1, 2) else {
        unreachable!()
    };
    words.decision = v1::TaskReviewDecision::Return as i32;
    words.return_note = "The test for an empty list is missing.".into();
    assert_eq!(
        execute::execute(&ctx, &Cmd::LocalTaskReviewDecide(words))
            .unwrap_err()
            .code,
        ErrorCode::ApprovalSignatureInvalid
    );
    assert_eq!(
        execute::execute(&ctx, &decide("q", 1, 2)).unwrap_err().code,
        ErrorCode::TaskNotFound
    );
    assert_eq!(
        execute::execute(&ctx, &decide(project, 2, 3))
            .unwrap_err()
            .code,
        ErrorCode::TaskReviewStale
    );
    execute::execute(&ctx, &decide(project, 1, 4)).unwrap();
    assert_eq!(
        execute::execute(&ctx, &decide(project, 1, 4))
            .unwrap_err()
            .code,
        ErrorCode::ApprovalSignatureInvalid
    );
    execute::execute(&ctx, &decide(project, 1, 5)).unwrap();
    let reopened =
        crate::mesh_server::MeshServer::new(&dir.join("next"), Limits::default()).unwrap();
    reopened.open_local_boards(&dir, node, &Default::default());
    let reopened_mesh = reopened.mesh();
    let (_, rows) = reopened_mesh.lock().unwrap().export_tasks();
    assert_eq!(rows.len(), 1);
    let review = rows[0].review.as_ref().unwrap();
    assert_eq!(review.metadata.state(), v1::TaskReviewState::Accepted);
    assert_eq!(review.metadata.reviewer_id, "owner");
    assert_eq!(review.refs, ["proof"]);
    assert_eq!(rows[0].creator.as_ref(), Some(&agent));
    drop(reopened);
    drop(ctx);
    drop(guarded);
    drop(mesh);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod listed_terminal_tests {
    use super::idempotency_tests::{agent_of, git, sh_on_path};
    use super::*;

    /// t-5867: a person's keys and size reach a terminal while the supervisor's lock is held (an agent's start or stop holds it for
    /// 80–160 ms), and so does a new window's subscription (t-5903). Once the agent is stopped, keys and sizes are refused as before
    /// (`agent.not_found`), and a subscription gets its last screen (ADR-0100 Amendment C).
    #[test]
    fn input_size_and_a_subscription_reach_a_terminal_while_the_supervisor_is_busy() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
            return;
        }
        if !sh_on_path() {
            crate::log_line!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-listed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: "p".into(),
                name: "proj".into(),
                root: repo,
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        let server = ControlServer::start(&sock, Arc::clone(&ctx)).unwrap();
        let mut c = Client::connect(&sock).unwrap();
        let agent = agent_of(c.call(Cmd::AgentStart(v1::AgentStart {
            kind: "shell".into(),
            ..Default::default()
        })));
        let tid = format!("t-{agent}");
        c.call_on(
            3,
            Cmd::TerminalSubscribe(v1::TerminalSubscribe {
                terminal_id: tid.clone(),
                format: "terminal.raw".into(),
                history_lines: 0,
            }),
        )
        .unwrap()
        .unwrap();

        // The supervisor busy (as during a start): the keys and a size are still answered.
        let held = ctx.supervisor.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (sock2, tid2) = (sock.clone(), tid.clone());
        std::thread::spawn(move || {
            let mut k = Client::connect(&sock2).unwrap();
            let typed = k.call(Cmd::TerminalInput(v1::TerminalInput {
                terminal_id: tid2.clone(),
                data: b"echo listed-$((6*7))\n".to_vec(),
            }));
            let sized = k.call(Cmd::TerminalResize(v1::TerminalResize {
                terminal_id: tid2.clone(),
                cols: 91,
                rows: 29,
            }));
            let watched = k.call_on(
                5,
                Cmd::TerminalSubscribe(v1::TerminalSubscribe {
                    terminal_id: tid2,
                    format: "terminal.raw".into(),
                    history_lines: 100,
                }),
            );
            let _ = tx.send((typed, sized, watched));
        });
        let (typed, sized, watched) = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("input, size or a subscription waited for the supervisor's lock");
        assert!(matches!(typed, Ok(Ok(_))), "{typed:?}");
        assert!(matches!(sized, Ok(Ok(_))), "{sized:?}");
        assert!(matches!(watched, Ok(Ok(_))), "{watched:?}");
        drop(held);
        let (mut seen, mut size) = (Vec::new(), None);
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end
            && (size.is_none() || !String::from_utf8_lossy(&seen).contains("listed-42"))
        {
            if let Some(f) = c.read_frame(Some(Duration::from_millis(100))).unwrap() {
                if f.stream_id == 3 && f.kind == KIND_TERM_DATA {
                    seen.extend_from_slice(&f.payload);
                } else if f.stream_id == 3
                    && f.kind == KIND_TERM_RESIZE
                    && f.payload == [91u8, 0, 29, 0]
                {
                    // Not the size frame of the subscription's own repaint, which came first.
                    size = Some(f.payload.clone());
                }
            }
        }
        assert!(
            String::from_utf8_lossy(&seen).contains("listed-42"),
            "the key reached the shell"
        );
        assert_eq!(
            size,
            Some([91u8, 0, 29, 0].to_vec()),
            "the size reached the terminal"
        );

        // Stopped: out of the list with its handle, and a key is refused as before.
        c.call(Cmd::AgentStop(v1::AgentStop {
            agent_id: agent.clone(),
            stop_helpers: false,
        }))
        .unwrap()
        .unwrap();
        assert!(ctx
            .terminals
            .get(&crate::terminal::TerminalKey::Agent(agent))
            .is_none());
        let refused = c
            .call(Cmd::TerminalInput(v1::TerminalInput {
                terminal_id: tid.clone(),
                data: b"x".to_vec(),
            }))
            .unwrap()
            .unwrap_err();
        assert_eq!(refused.code, "agent.not_found");
        let refused = c
            .call(Cmd::TerminalResize(v1::TerminalResize {
                terminal_id: tid.clone(),
                cols: 80,
                rows: 24,
            }))
            .unwrap()
            .unwrap_err();
        assert_eq!(refused.code, "agent.not_found");
        c.call_on(
            7,
            Cmd::TerminalSubscribe(v1::TerminalSubscribe {
                terminal_id: tid,
                format: "terminal.raw".into(),
                history_lines: 0,
            }),
        )
        .unwrap()
        .unwrap();
        let mut kinds = Vec::new();
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end && !kinds.contains(&KIND_TERM_EXIT) {
            if let Some(f) = c.read_frame(Some(Duration::from_millis(100))).unwrap() {
                if f.stream_id == 7 {
                    if f.kind == KIND_TERM_SNAPSHOT {
                        assert!(String::from_utf8_lossy(&f.payload).contains("listed-42"));
                    }
                    kinds.push(f.kind);
                }
            }
        }
        assert_eq!(
            kinds,
            [KIND_TERM_SNAPSHOT, KIND_TERM_RESIZE, KIND_TERM_EXIT]
        );
        drop(c);
        drop(server);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod split_start_tests {
    use super::idempotency_tests::{agent_of, git, sh_on_path};
    use super::*;

    /// t-5903: an agent's start lets the supervisor's lock go while its worktree is made (`git worktree add`, half of a start), so other
    /// commands are answered meanwhile; and that start keeps its place among the node's limits, so a second start cannot take it too.
    #[test]
    fn a_start_making_its_worktree_holds_no_lock_and_keeps_its_place() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
            return;
        }
        if !sh_on_path() {
            crate::log_line!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-split-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits {
                max_agents: Some(1),
            },
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        // The first start waits in its second step until let go; a start after it goes straight through.
        let (entered_tx, entered) = std::sync::mpsc::channel::<()>();
        let (go, go_rx) = std::sync::mpsc::channel::<()>();
        let (entered_tx, go_rx) = (Mutex::new(entered_tx), Mutex::new(go_rx));
        let waited = std::sync::atomic::AtomicBool::new(false);
        sup.set_worktree_hook(Arc::new(move || {
            if !waited.swap(true, Ordering::SeqCst) {
                let _ = entered_tx.lock().unwrap().send(());
                let _ = go_rx.lock().unwrap().recv_timeout(Duration::from_secs(30));
            }
        }));
        let ctx = Arc::new(ControlContext::new(
            Arc::new(Mutex::new(sup)),
            vec![ProjectEntry {
                id: "p".into(),
                name: "proj".into(),
                root: repo,
            }],
            dir.join("worktrees"),
            "n".into(),
            None,
            None,
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        ));
        let sock = dir.join("c.sock");
        let server = ControlServer::start(&sock, Arc::clone(&ctx)).unwrap();
        let start = |sock: PathBuf| {
            std::thread::spawn(move || {
                Client::connect(&sock)
                    .unwrap()
                    .call(Cmd::AgentStart(v1::AgentStart {
                        kind: "shell".into(),
                        ..Default::default()
                    }))
            })
        };
        let first = start(sock.clone());
        entered
            .recv_timeout(Duration::from_secs(20))
            .expect("the first start reached its worktree");

        // Making its worktree: the supervisor's lock is free, and the start holds the one place.
        let mut c = Client::connect(&sock).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let sock = sock.clone();
            std::thread::spawn(move || {
                let _ = tx.send(
                    Client::connect(&sock)
                        .unwrap()
                        .call(Cmd::AgentList(v1::AgentList::default())),
                );
            });
        }
        let listed = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("agent.list waited for a start's worktree");
        assert!(matches!(listed, Ok(Ok(_))), "{listed:?}");
        let refused = c
            .call(Cmd::AgentStart(v1::AgentStart {
                kind: "shell".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap_err();
        assert_eq!(refused.code, "node.resource_limit");

        go.send(()).unwrap();
        let agent = agent_of(first.join().unwrap());
        assert!(ctx.sup().terminal(&AgentId::new(agent.clone())).is_some());
        c.call(Cmd::AgentStop(v1::AgentStop {
            agent_id: agent,
            stop_helpers: false,
        }))
        .unwrap()
        .unwrap();
        // Stopped, its place is free again: the next start goes through.
        agent_of(start(sock.clone()).join().unwrap());
        drop(c);
        drop(server);
        drop(ctx);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod let_go_tests {
    use super::*;
    use crate::terminal::{OutputSubscription, Snapshot, TerminalHandle, TerminalOptions};

    /// A terminal started as a held one (through the holder, as far as the terminal knows), running the fake agent.
    fn held_terminal() -> TerminalHandle {
        let pty = agora_platform::spawn(&agora_platform::PtyConfig {
            argv: vec![crate::supervisor::fake_agent_bin::path()],
            cwd: None,
            env: Vec::new(),
            cols: 80,
            rows: 24,
            limits: Default::default(),
            sandbox: None,
            identity: None,
            env_remove: Vec::new(),
            pass: None,
            spawned: None,
        })
        .unwrap();
        let options = TerminalOptions {
            size: agora_vt::Size { cols: 80, rows: 24 },
            scrollback: 100,
        };
        TerminalHandle::start_held(pty, options, b"", None, false, None).unwrap()
    }

    /// Runs `pump` for one subscription until its stream ends, and returns the kinds of the frames it wrote. A stream that does not
    /// end within 20 s fails the test rather than hang it.
    fn pumped(dir: &Path, snap: Snapshot, sub: OutputSubscription) -> Vec<u8> {
        let dir = dir.to_path_buf();
        let (done, kinds) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(pump_until_end(&dir, &snap, &sub));
        });
        kinds
            .recv_timeout(Duration::from_secs(20))
            .expect("the stream did not end within 20 s")
    }

    fn pump_until_end(dir: &Path, snap: &Snapshot, sub: &OutputSubscription) -> Vec<u8> {
        // A path of its own each time: a child that another test is just starting holds the lock of a socket closed a moment ago.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let sock = dir.join(format!("p{n}.sock"));
        let listener = local_listen(&sock).unwrap();
        let mut client = local_connect(&sock).unwrap();
        let served = listener.accept().unwrap();
        let writer: SharedWriter = Arc::new(Mutex::new(served));
        let (alive, stop) = (AtomicBool::new(true), AtomicBool::new(false));
        pump(&writer, 3, Vec::new(), snap, sub, &alive, &stop);
        let _ = writer.lock().map(|w| w.shutdown());
        drop(writer);
        let mut bytes = Vec::new();
        let _ = client.read_to_end(&mut bytes);
        let mut dec = Decoder::new(DEFAULT_MAX_PAYLOAD);
        dec.push(&bytes);
        let mut kinds = Vec::new();
        while let Ok(Some(f)) = dec.next_frame() {
            kinds.push(f.kind);
        }
        kinds
    }

    /// t-12083: a node that stops lets go of a held terminal (the holder keeps its process running for the next node). Each stream
    /// of it ends with a close, never an exit: a window told the process ended never subscribes again, and kept the screen it had,
    /// with no output, after the next node took the terminal up (W5 in scripts/e2e-terminal-wheel.mjs). A process that ends is
    /// still told as an exit.
    #[test]
    fn a_held_terminal_the_node_lets_go_ends_its_streams_with_a_close_not_an_exit() {
        if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-letgo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Let go. The fake agent's terminal is the node's own here, so dropping the handle ends it, as the end of the reading ends
        // a real held terminal's subscriptions. The stream ends only once the process was reaped, so no fake agent is left behind.
        let t = held_terminal();
        let (_, snap, sub) = t.watch().subscribe_with_history(0);
        t.detach();
        drop(t);
        let kinds = pumped(&dir, snap, sub);
        assert_eq!(kinds.last(), Some(&STREAM_CLOSE), "let go: {kinds:?}");
        assert!(!kinds.contains(&KIND_TERM_EXIT), "let go: {kinds:?}");

        // Not let go: the process ending is an exit, as before.
        let t = held_terminal();
        let (_, snap, sub) = t.watch().subscribe_with_history(0);
        drop(t);
        let kinds = pumped(&dir, snap, sub);
        assert_eq!(kinds.last(), Some(&KIND_TERM_EXIT), "ended: {kinds:?}");
        assert!(!kinds.contains(&STREAM_CLOSE), "ended: {kinds:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-12083: a clean stop hands each held terminal's screen over through the bounded shutdown worker ([`TerminalHandle::handoff_job`],
    /// ADR-0183) rather than [`TerminalHandle::detach`]: its streams end with a close too.
    #[test]
    fn a_held_terminal_handed_over_at_a_clean_stop_ends_its_streams_with_a_close() {
        if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-ctl-handoff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut t = held_terminal();
        let (_, snap, sub) = t.watch().subscribe_with_history(0);
        let job = t.handoff_job().expect("a held terminal hands over");
        let worker = std::thread::spawn(job);
        // The worker marks the terminal let go before it stops the reading. Here the terminal is the node's own, whose reading does
        // not stop on its own, so the process is ended once the mark is there; the worker then finds the reader done.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !sub.let_go() {
            assert!(
                Instant::now() < deadline,
                "the worker never marked the terminal let go"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        t.kill().unwrap();
        let kinds = pumped(&dir, snap, sub);
        // The worker ends once the reader did (bounded here too, so a regression fails instead of hanging the suite).
        let deadline = Instant::now() + Duration::from_secs(20);
        while !worker.is_finished() {
            assert!(
                Instant::now() < deadline,
                "the hand-over worker did not end"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = worker.join();
        drop(t);
        assert_eq!(kinds.last(), Some(&STREAM_CLOSE), "handed over: {kinds:?}");
        assert!(!kinds.contains(&KIND_TERM_EXIT), "handed over: {kinds:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// ADR-0200 layer 1 (t-12291): a decision on a card raised for a terminal agent's permission hook goes to that hook as a word; one for
/// a question already closed is refused `approval.answered_elsewhere`; "always" is never taken; any key into the agent's terminal
/// ends its question before it is written.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod hook_ask_resolve_tests {
    use super::*;
    use crate::approvals::{signed_message, NodeApprovals, Pending, Verifier};
    use crate::hook_ask::{AskDecision, AskEnd, CardEvents, HookAsks};

    /// A device "signs" by prefixing `key` to the message.
    struct Fake;

    impl Verifier for Fake {
        fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
            device == "phone" && signature.strip_prefix(b"key".as_slice()) == Some(message)
        }
    }

    struct Quiet;

    impl CardEvents for Quiet {
        fn raised(&self, _p: &Pending) {}
        fn withdrawn(&self, _approval_id: &str) {}
    }

    fn context() -> (ControlContext, Arc<HookAsks>, Arc<NodeApprovals>) {
        let approvals = Arc::new(NodeApprovals::new("node-1", Box::new(Fake)));
        let asks = Arc::new(HookAsks::new(
            Arc::clone(&approvals),
            Arc::new(Quiet) as Arc<dyn CardEvents>,
        ));
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(Supervisor::new(
                crate::supervisor::SupervisorConfig {
                    node: agora_core::NodeId::new("node-1"),
                    restart: crate::supervisor::RestartPolicy::default(),
                    terminal: crate::terminal::TerminalOptions::default(),
                    limits: crate::supervisor::NodeLimits::default(),
                },
            ))),
            Vec::new(),
            std::env::temp_dir().join("agora-hook-ask-resolve-unused"),
            "node-1".into(),
            None,
            None,
            Some(Arc::clone(&approvals)),
            Arc::new(crate::chat::ChatBoard::new()),
        )
        .with_hook_asks(Arc::clone(&asks));
        (ctx, asks, approvals)
    }

    fn resolve(id: &str, approved: bool, scope: v1::ApprovalScope) -> Cmd {
        let mut signature = b"key".to_vec();
        signature.extend(signed_message("node-1", id, approved));
        Cmd::ApprovalResolve(v1::ApprovalResolve {
            approval_id: id.into(),
            approved,
            signer_device_id: "phone".into(),
            signature,
            scope: scope as i32,
            ..Default::default()
        })
    }

    fn open(asks: &HookAsks, agent: &str) -> crate::hook_ask::Opened {
        asks.open(
            &AgentId::new(agent),
            "Bash",
            "ls",
            crate::daemon::now_ms(),
            60_000,
        )
        .unwrap()
    }

    #[test]
    fn allow_and_deny_reach_the_waiting_hook() {
        let (ctx, asks, approvals) = context();
        let opened = open(&asks, "agent-1");
        execute::execute(
            &ctx,
            &resolve(&opened.approval_id, true, v1::ApprovalScope::Once),
        )
        .unwrap();
        assert_eq!(opened.answer.try_recv(), Ok(AskDecision::Allow));
        assert!(!approvals.is_pending(&opened.approval_id));
        let opened = open(&asks, "agent-1");
        execute::execute(
            &ctx,
            &resolve(&opened.approval_id, false, v1::ApprovalScope::Unspecified),
        )
        .unwrap();
        assert_eq!(opened.answer.try_recv(), Ok(AskDecision::Deny));
        assert_eq!(asks.open_count(), 0);
    }

    #[test]
    fn always_is_refused_and_a_bad_signature_spends_nothing() {
        let (ctx, asks, approvals) = context();
        let opened = open(&asks, "agent-1");
        let err = execute::execute(
            &ctx,
            &resolve(&opened.approval_id, true, v1::ApprovalScope::Always),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::ApprovalScopeUnavailable);
        let Cmd::ApprovalResolve(mut forged) =
            resolve(&opened.approval_id, true, v1::ApprovalScope::Once)
        else {
            unreachable!()
        };
        forged.signature = b"nope".to_vec();
        let err = execute::execute(&ctx, &Cmd::ApprovalResolve(forged)).unwrap_err();
        assert_eq!(err.code, ErrorCode::ApprovalSignatureInvalid);
        assert!(approvals.is_pending(&opened.approval_id));
        assert!(opened.answer.try_recv().is_err(), "the hook still waits");
        execute::execute(
            &ctx,
            &resolve(&opened.approval_id, true, v1::ApprovalScope::Once),
        )
        .unwrap();
        assert_eq!(opened.answer.try_recv(), Ok(AskDecision::Allow));
    }

    #[test]
    fn a_decision_after_the_question_closed_is_answered_elsewhere() {
        let (ctx, asks, approvals) = context();
        let opened = open(&asks, "agent-1");
        assert!(asks.close_agent(&AgentId::new("agent-1"), AskEnd::Elsewhere));
        let err = execute::execute(
            &ctx,
            &resolve(&opened.approval_id, true, v1::ApprovalScope::Once),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::ApprovalAnsweredElsewhere);
        assert_eq!(
            opened.answer.try_recv(),
            Ok(AskDecision::Ended(AskEnd::Elsewhere))
        );
        assert!(!approvals.is_pending(&opened.approval_id));
        // A decision answered once is not taken twice either.
        let opened = open(&asks, "agent-1");
        let allow = resolve(&opened.approval_id, true, v1::ApprovalScope::Once);
        execute::execute(&ctx, &allow).unwrap();
        assert_eq!(
            execute::execute(&ctx, &allow).unwrap_err().code,
            ErrorCode::ApprovalAnsweredElsewhere
        );
    }

    #[test]
    fn a_single_key_into_the_agents_terminal_ends_its_question() {
        let (ctx, asks, _) = context();
        for key in [b"1".to_vec(), vec![0x1b]] {
            let opened = open(&asks, "agent-1");
            let other = open(&asks, "agent-2");
            // The agent has no terminal here: the key is refused, but the question ended before it was written.
            let _ = execute::execute(
                &ctx,
                &Cmd::TerminalInput(v1::TerminalInput {
                    terminal_id: "t-agent-1".into(),
                    data: key.clone(),
                }),
            );
            assert_eq!(
                opened.answer.try_recv(),
                Ok(AskDecision::Ended(AskEnd::Elsewhere)),
                "{key:?}"
            );
            assert!(
                other.answer.try_recv().is_err(),
                "another agent's stays open"
            );
            asks.close_agent(&AgentId::new("agent-2"), AskEnd::Closed);
        }
    }

    /// agent-249's M1: the person coming back to the window re-focuses the terminal, which sends a focus report; that and the
    /// mouse's reports leave the question open, and the key typed after them (in the same write) ends it.
    #[test]
    fn the_terminals_own_reports_leave_the_question_open() {
        let (ctx, asks, _) = context();
        let opened = open(&asks, "agent-1");
        let input = |data: &[u8]| {
            let _ = execute::execute(
                &ctx,
                &Cmd::TerminalInput(v1::TerminalInput {
                    terminal_id: "t-agent-1".into(),
                    data: data.to_vec(),
                }),
            );
        };
        input(b"\x1b[I");
        input(b"\x1b[<0;3;4M\x1b[<0;3;4m\x1b[O");
        assert!(opened.answer.try_recv().is_err(), "still open");
        assert_eq!(asks.open_count(), 1);
        input(b"\x1b[I1");
        assert_eq!(
            opened.answer.try_recv(),
            Ok(AskDecision::Ended(AskEnd::Elsewhere))
        );
        assert_eq!(asks.open_count(), 0);
    }
}

/// ADR-0190 Amendment C (t-12314 step 2, agent-249's M1 (b) and S3): a decision on a version 3 host's card, through `execute`. The
/// node's `skip_permissions` policy is checked again when the decision arrives, so an ALWAYS signed for a card raised under `allow`
/// is refused once the policy no longer allows it, and nothing reaches the host; the host cards' route is never an adapter's.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod host_ask_resolve_tests {
    use super::*;
    use crate::approvals::{always_signed_message, NodeApprovals, Pending, Verifier, HOST_ROUTE};
    use crate::hook_ask::CardEvents;
    use crate::host_ask::{Held, HostAsks, Outcome};
    use crate::launch_options::SkipPermissions as S;

    /// A device "signs" by prefixing `key` to the message.
    struct Fake;

    impl Verifier for Fake {
        fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
            device == "phone" && signature.strip_prefix(b"key".as_slice()) == Some(message)
        }
    }

    struct Quiet;

    impl CardEvents for Quiet {
        fn raised(&self, _p: &Pending) {}
        fn withdrawn(&self, _approval_id: &str) {}
    }

    /// A node's control context, with the host cards attached or not.
    fn context(host: bool) -> (ControlContext, Arc<HostAsks>, Arc<NodeApprovals>) {
        let approvals = Arc::new(NodeApprovals::new("node-1", Box::new(Fake)));
        let asks = Arc::new(HostAsks::new(
            Arc::clone(&approvals),
            Arc::new(Quiet) as Arc<dyn CardEvents>,
        ));
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(Supervisor::new(
                crate::supervisor::SupervisorConfig {
                    node: agora_core::NodeId::new("node-1"),
                    restart: crate::supervisor::RestartPolicy::default(),
                    terminal: crate::terminal::TerminalOptions::default(),
                    limits: crate::supervisor::NodeLimits::default(),
                },
            ))),
            Vec::new(),
            std::env::temp_dir().join("agora-host-ask-resolve-unused"),
            "node-1".into(),
            None,
            None,
            Some(Arc::clone(&approvals)),
            Arc::new(crate::chat::ChatBoard::new()),
        );
        let ctx = if host {
            ctx.with_host_asks(Arc::clone(&asks))
        } else {
            ctx
        };
        (ctx, asks, approvals)
    }

    /// An ALWAYS decision signed correctly for `card` as the node holds it.
    fn always(card: &Pending) -> Cmd {
        let mut signature = b"key".to_vec();
        signature.extend(always_signed_message("node-1", &card.id, card));
        Cmd::ApprovalResolve(v1::ApprovalResolve {
            approval_id: card.id.clone(),
            approved: true,
            signer_device_id: "phone".into(),
            signature,
            scope: v1::ApprovalScope::Always as i32,
            ..Default::default()
        })
    }

    /// Opens a card offering the session (as raised under `allow`) and gives it as the node holds it, with its connection's side.
    fn open(asks: &HostAsks, approvals: &NodeApprovals, agent: &str) -> (Pending, Held) {
        let held = asks
            .open(
                &AgentId::new(agent),
                "req-1",
                "Bash",
                "ls",
                true,
                crate::daemon::now_ms(),
                60_000,
            )
            .unwrap();
        (approvals.waiting().pop().unwrap(), held)
    }

    #[test]
    fn a_session_answer_is_checked_against_the_policy_again_when_it_arrives() {
        let (ctx, asks, approvals) = context(true);
        for policy in [S::ConfinedOnly, S::Forbid] {
            let (card, held) = open(&asks, &approvals, "agent-1");
            assert!(card.offer.always.is_some(), "raised under allow");
            ctx.sup().set_skip_permissions(policy);
            let err = execute::execute(&ctx, &always(&card)).unwrap_err();
            assert_eq!(err.code, ErrorCode::ApprovalScopeForbidden, "{policy:?}");
            assert!(
                approvals.is_pending(&card.id),
                "{policy:?}: the card stays open"
            );
            assert!(asks.would_wait(&card.id), "{policy:?}: not answering");
            assert!(held.orders.try_recv().is_err(), "{policy:?}: no frame");
            ctx.sup().set_skip_permissions(S::Allow);
            assert!(asks.close_agent(&AgentId::new("agent-1")));
        }
        // Under `allow` the same answer goes to the host as `session`, and its `accepted` settles it.
        let (card, held) = open(&asks, &approvals, "agent-1");
        let host = std::thread::spawn(move || {
            let order = held.orders.recv_timeout(Duration::from_secs(5)).unwrap();
            order.reply.send(Outcome::Accepted).unwrap();
            order.frame
        });
        execute::execute(&ctx, &always(&card)).unwrap();
        let frame = host.join().unwrap();
        assert!(frame.contains(r#""scope":"session""#), "{frame}");
        assert!(!approvals.is_pending(&card.id));
        assert_eq!(asks.open_count(), 0);
    }

    #[test]
    fn the_host_cards_route_is_never_an_adapters() {
        let (ctx, _, approvals) = context(false);
        let agent = AgentId::new("agent-1");
        // An adapter that names the route gets no card, and nothing is consumed.
        assert!(approvals
            .request(&agent, HOST_ROUTE, "Bash", "ls", crate::daemon::now_ms())
            .is_none());
        assert_eq!(approvals.pending_count(), 0);
        // A host card answered where no host cards are attached (it cannot be, on a node) reaches no adapter.
        let card = approvals
            .request_host(
                &agent,
                "Bash",
                "ls",
                crate::daemon::now_ms(),
                60_000,
                crate::approvals::Offer::once_only(),
            )
            .unwrap();
        let mut signature = b"key".to_vec();
        signature.extend(crate::approvals::signed_message("node-1", &card.id, true));
        let err = execute::execute(
            &ctx,
            &Cmd::ApprovalResolve(v1::ApprovalResolve {
                approval_id: card.id.clone(),
                approved: true,
                signer_device_id: "phone".into(),
                signature,
                scope: v1::ApprovalScope::Once as i32,
                ..Default::default()
            }),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::ApprovalAnsweredElsewhere);
    }
}

/// t-13602 (review), through the control socket: the answer "nobody knows whether it arrived" is not kept under the key, so after its ten
/// minutes the same message under the same key is tried, not answered from memory.
#[cfg(unix)]
#[cfg(test)]
#[test]
#[allow(clippy::unwrap_used)]
fn a_message_nobody_knows_of_is_tried_again_under_its_key_after_its_ten_minutes() {
    let dir = std::env::temp_dir().join(format!("agora-ctl-unknown-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a = v1::AgentPrompt {
        agent_id: "nobody".into(),
        text: "hello".into(),
        ..Default::default()
    };
    // The node before was cut while it took the message, ten minutes less eight seconds ago (room for a busy machine).
    const TEN_MINUTES: u64 = 10 * 60 * 1000;
    let at = crate::daemon::now_ms() - TEN_MINUTES + 8000;
    let line = format!("{at} s {}\n", message_keys::hash_of("k", &a));
    std::fs::write(dir.join(message_keys::FILE), line).unwrap();
    let ctx = ControlContext::new(
        Arc::new(Mutex::new(Supervisor::new(
            crate::supervisor::SupervisorConfig {
                node: agora_core::NodeId::new("n"),
                restart: crate::supervisor::RestartPolicy::default(),
                terminal: crate::terminal::TerminalOptions::default(),
                limits: crate::supervisor::NodeLimits::default(),
            },
        ))),
        Vec::new(),
        dir.join("worktrees"),
        "n".into(),
        None,
        None,
        None,
        Arc::new(crate::chat::ChatBoard::new()),
    )
    .with_message_keys(&dir);
    let sock = dir.join("c.sock");
    let server = ControlServer::start(&sock, Arc::new(ctx)).unwrap();
    let mut c = Client::connect(&sock).unwrap();
    let mut send = || {
        c.call_with_key("k", Cmd::AgentPrompt(a.clone()))
            .unwrap()
            .unwrap_err()
            .code
    };
    assert_eq!(send(), "node.timeout");
    while crate::daemon::now_ms() <= at + TEN_MINUTES {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(send(), "agent.not_found", "it was not tried");
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}
