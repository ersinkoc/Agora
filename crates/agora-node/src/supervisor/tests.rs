use super::*;

impl Supervisor {
    /// t-18578: the adapter finishes its turn, then starts another before the
    /// settling prompt can go out. Drive the normal Working event path.
    #[allow(clippy::unwrap_used)]
    pub(crate) fn adapter_works_while_settling(&mut self, agent: &AgentId) {
        let now = Instant::now();
        let e = self.adapters.get_mut(agent).unwrap();
        if !e.capabilities.iter().any(|c| c == "turns") {
            e.capabilities.push("turns".into());
        }
        let next = e.rich.finish(now).unwrap();
        e.settling = Some((next, now + TURN_SETTLE));
        e.replayed.push(AdapterEvent::State {
            session_id: e.session_id.clone(),
            state: AgentState::Working,
            message: String::new(),
        });
    }

    /// t-17689: exercise the restart without a preceding exit draining the queue.
    #[allow(clippy::unwrap_used)]
    pub(crate) fn restart_without_exit(&mut self, agent: &AgentId) -> Vec<SupervisorEvent> {
        let mut events = Vec::new();
        // The adapter goes away before answering a cancel that names the waiting messages.
        let (call, waiting) = self.prepare_cancel_turn(agent, true).unwrap();
        let generation = call.generation();
        drop(call);
        self.restart_adapter(agent, Instant::now(), &mut events);
        assert!(self.adapters[agent].dropping.is_empty());
        assert!(self
            .adapter_turn_cancelled(agent, generation, &waiting)
            .is_empty());
        events
    }
}

/// A failed assertion must also let the fixture's child finish waiting.
struct ReleaseFileOnDrop(PathBuf);

impl Drop for ReleaseFileOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::write(&self.0, "ready");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod hold_rest_tests {
    use super::*;

    /// ADR-0117 (agora-ac's read of 0b2eb1f5): a kind whose only rest-like rule is a hold still "detects", so a dispatch waiting for it
    /// is never pasted into the view the hold keeps (`between_turns(Unknown, true)` holds it).
    #[test]
    fn a_kind_with_a_hold_rule_detects_rest() {
        let manifest = |rules: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 8\n[process]\nlaunch = [\"k\"]\n{rules}"
            ))
            .unwrap()
        };
        let working = "[[rules]]\nid = \"w\"\nstate = \"working\"\npriority = 800\nregion = \"bottom_lines(3)\"\ncontains = \"busy\"\n";
        let hold = "[[rules]]\nid = \"pager\"\nstate = \"hold\"\npriority = 850\nregion = \"bottom_lines(3)\"\ncontains = \"(END)\"\n";
        assert!(!detects_rest(&manifest(working)));
        assert!(detects_rest(&manifest(&format!("{working}{hold}"))));
        assert!(!crate::task_dispatch::between_turns(
            AgentState::Unknown,
            true
        ));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod adapter_option_tests {
    use super::*;

    /// A held adapter agent taken up: the ledger's state is the adapter's own word unless it is `Unknown`.
    #[test]
    fn a_taken_up_adapter_agents_state_is_its_own_unless_unknown() {
        use AgentState::*;
        for (state, reported) in [
            (Working, true),
            (Blocked, true),
            (Idle, true),
            (Done, true),
            (Unknown, false),
        ] {
            assert_eq!(held_state_reported(state), reported, "{state:?}");
        }
    }

    /// `AgentStateChanged.reported` follows where the state came from: the agent's own report sets it (also for the state the screen
    /// already showed), a screen reading never changes it, and a fact of the node's own clears it only when it changes the state
    /// or leaves it `Unknown`.
    #[test]
    fn the_reported_flag_follows_where_the_state_came_from() {
        let mut agent = Agent::new(
            AgentId::new("agent-1"),
            agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            NodeId::new("n"),
            None,
            "fake",
            IntegrationLevel::L1Manifest,
        );
        let mut reported = false;
        let mut step = |state, origin| {
            let mut events = Vec::new();
            apply_state(&mut agent, &mut reported, state, origin, &mut events);
            let said = events
                .into_iter()
                .map(|e| match e {
                    SupervisorEvent::StateChanged {
                        state, reported, ..
                    } => (state, reported),
                    other => panic!("{other:?}"),
                })
                .collect::<Vec<_>>();
            (said, reported)
        };
        use AgentState::{Blocked, Done, Unknown, Working};
        assert_eq!(
            step(Working, Origin::Screen),
            (vec![(Working, false)], false)
        );
        assert_eq!(step(Working, Origin::Screen), (vec![], false));
        // The agent says what the screen showed: only where it came from changed.
        assert_eq!(step(Working, Origin::Agent), (vec![(Working, true)], true));
        assert_eq!(step(Working, Origin::Agent), (vec![], true));
        // The screen does not outrank it, and does not take the flag away.
        assert_eq!(step(Blocked, Origin::Screen), (vec![], true));
        assert_eq!(step(Done, Origin::Agent).0, [(Done, true)]);
        // A stop of an agent that said it was done: nothing new, the state is still its word.
        assert_eq!(step(Done, Origin::Node), (vec![], true));
        // An end that changes the state is the node's fact.
        assert_eq!(step(Blocked, Origin::Agent).0, [(Blocked, true)]);
        assert_eq!(step(Done, Origin::Node), (vec![(Done, false)], false));
        // The agent says it does not know, then its process crashes: the state is the same, but no longer its own word.
        assert_eq!(step(Unknown, Origin::Agent), (vec![(Unknown, true)], true));
        assert_eq!(step(Unknown, Origin::Node), (vec![(Unknown, false)], false));
        assert_eq!(step(Unknown, Origin::Node), (vec![], false));
    }

    /// #896: an agent given the mesh may read (and so run) the mesh bridge it is told to start, the node's own executable, which may
    /// sit in a folder only the user may open; that file is added to what it may read, not its folder.
    #[test]
    fn an_agent_with_the_mesh_may_read_the_bridge_program_and_only_that_file() {
        let root = std::env::temp_dir().join(format!("agora-sup-bridge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (worktree, programs) = (root.join("work"), root.join("programs"));
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::create_dir_all(&programs).unwrap();
        let bridge = programs.join("agora-bridge");
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"meshy\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"claude\"]\n\
                 [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP = \"{mcp_command} mesh stdio\"\n",
            )
            .unwrap(),
        );
        let (command, socket) = (bridge.clone(), worktree.join("mesh.sock"));
        sup.set_launch_hook(Box::new(move |_| {
            Some(agora_adapters::inject::Endpoint {
                command: command.clone(),
                socket: socket.clone(),
            })
        }));
        let extras = sup
            .inject(&AgentId::new("agent-1"), "meshy", "p", &worktree, None)
            .unwrap();
        assert_eq!(
            extras.read,
            vec![bridge],
            "the bridge file itself, not its folder"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0122 step 5 (review of 5c7c1410): a kind with `[skills]` and no `[mcp]` gets the shared skills too; they need no mesh.
    #[test]
    fn a_kind_with_skills_and_no_mesh_gets_its_shared_skills() {
        let root = std::env::temp_dir().join(format!("agora-sup-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (worktree, skills) = (root.join("work"), root.join("skills"));
        std::fs::create_dir_all(&worktree).unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"skilled\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 7\n[process]\nlaunch = [\"claude\"]\n\
                 [skills]\nlayout = \"claude_plugin\"\nflag = [\"--plugin-dir\", \"{skills_dir}\"]\n",
            )
            .unwrap(),
        );
        sup.set_launch_hook(Box::new(|_| None));
        let dir = skills.clone();
        sup.set_shared_hook(Box::new(move |_, _, _, servers, layout| {
            assert!(!servers, "no servers without the mesh");
            assert!(layout.is_some());
            Some(SharedGiven {
                servers_file: PathBuf::new(),
                servers: Vec::new(),
                skills_dir: dir.clone(),
                skills: vec![("review".into(), agora_protocol::v1::SkillDef::default())],
            })
        }));
        let extras = sup
            .inject(&AgentId::new("agent-1"), "skilled", "p", &worktree, None)
            .unwrap();
        assert_eq!(
            extras.argv,
            [
                "--plugin-dir".to_string(),
                skills.to_string_lossy().into_owned()
            ]
        );
        assert_eq!(extras.read, vec![skills]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0155 point 11 (t-2983): a kind in the mesh that takes neither shared servers nor skills is still asked at its launch, with
    /// no way to take skills (`None`), so its start names the skills in its scope as not given; a kind outside the mesh with no
    /// `[skills]` is not asked at all.
    #[test]
    fn a_kind_in_the_mesh_without_skills_is_asked_so_its_start_says_what_it_did_not_get() {
        let root = std::env::temp_dir().join(format!("agora-sup-noskills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let worktree = root.join("work");
        std::fs::create_dir_all(&worktree).unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"meshy\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 7\n[process]\nlaunch = [\"meshy\"]\n\
                 [mcp]\nmethod = \"cli_flag\"\nflag = [\"--mcp\", \"{socket}\"]\n",
            )
            .unwrap(),
        );
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"plain\"\ndisplay_name = \"P\"\nversion = \"1\"\nmin_engine = 7\n[process]\nlaunch = [\"plain\"]\n",
            )
            .unwrap(),
        );
        let socket = worktree.join("mesh.sock");
        sup.set_launch_hook(Box::new(move |_| {
            Some(agora_adapters::inject::Endpoint {
                command: PathBuf::from("/opt/agora"),
                socket: socket.clone(),
            })
        }));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        sup.set_shared_hook(Box::new(move |_, _, kind, servers, skills| {
            seen.lock()
                .unwrap()
                .push((kind.to_string(), servers, skills.is_some()));
            Some(SharedGiven {
                servers_file: PathBuf::new(),
                servers: Vec::new(),
                skills_dir: PathBuf::new(),
                skills: Vec::new(),
            })
        }));
        let meshy = sup
            .inject(&AgentId::new("agent-1"), "meshy", "p", &worktree, None)
            .unwrap();
        sup.inject(&AgentId::new("agent-2"), "plain", "p", &worktree, None)
            .unwrap();
        assert_eq!(
            *asked.lock().unwrap(),
            [("meshy".to_string(), false, false)]
        );
        assert!(
            meshy.argv.iter().any(|a| a == "--mcp"),
            "the mesh is still given"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0122 decision 5: a kind that takes MCP servers as flags (`[mcp] server_flag`) gets each shared server as flags, kept apart
    /// from the injected arguments; the servers' file is the node's own record (not given to the agent), and the flags are made again
    /// from it, as pruned, before a restart.
    #[test]
    fn a_kind_that_takes_servers_as_flags_gets_them_from_the_nodes_record() {
        let root = std::env::temp_dir().join(format!("agora-sup-flags-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let worktree = root.join("work");
        std::fs::create_dir_all(&worktree).unwrap();
        let file = root.join("shared/agent-1.json");
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"flaggy\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 11\n[process]\nlaunch = [\"codex\"]\n\
                 [mcp]\nmethod = \"cli_flag\"\nflag = [\"-c\", \"mesh={socket_toml}\"]\n\
                 server_flag = [\"-c\", \"s.{server_name}.command={server_command_toml}\", \"-c\", \"s.{server_name}.args={server_args_toml}\"]\n\
                 server_url_flag = [\"-c\", \"s.{server_name}.url={server_url_toml}\"]\n",
            )
            .unwrap(),
        );
        let socket = worktree.join("mesh.sock");
        sup.set_launch_hook(Box::new(move |_| {
            Some(agora_adapters::inject::Endpoint {
                command: PathBuf::from("/opt/agora"),
                socket: socket.clone(),
            })
        }));
        let program = |name: &str| agora_adapters::inject::SharedServer {
            name: name.into(),
            command: "npx".into(),
            args: vec!["-y".into(), format!("{name}-server")],
            env: vec![("MODE".into(), "ro".into())],
            url: String::new(),
            headers: Vec::new(),
        };
        let web = agora_adapters::inject::SharedServer {
            name: "web".into(),
            command: String::new(),
            args: Vec::new(),
            env: Vec::new(),
            url: "https://mcp.example.com/mcp".into(),
            headers: Vec::new(),
        };
        let given = vec![program("db"), program("docs"), web];
        let for_hook = file.clone();
        sup.set_shared_hook(Box::new(move |_, _, _, servers, _| {
            assert!(servers, "a kind with server_flag takes servers");
            Some(SharedGiven {
                servers_file: for_hook.clone(),
                servers: given.clone(),
                skills_dir: PathBuf::new(),
                skills: Vec::new(),
            })
        }));
        let kept = file.clone();
        sup.set_kept_shared_hook(Box::new(move |_, _| (kept.clone(), PathBuf::new())));
        let id = AgentId::new("agent-1");
        let extras = sup.inject(&id, "flaggy", "p", &worktree, None).unwrap();
        let flags = |names: &[&str]| -> Vec<String> {
            names
                .iter()
                .flat_map(|n| {
                    if *n == "web" {
                        vec![
                            "-c".to_string(),
                            "s.web.url=\"https://mcp.example.com/mcp\"".to_string(),
                        ]
                    } else {
                        vec![
                            "-c".to_string(),
                            format!("s.{n}.command=\"npx\""),
                            "-c".to_string(),
                            format!("s.{n}.args=[\"-y\", \"{n}-server\"]"),
                        ]
                    }
                })
                .collect()
        };
        assert_eq!(extras.servers, flags(&["db", "docs", "web"]));
        assert!(
            extras.argv.iter().all(|a| !a.contains("s.db")),
            "{:?}",
            extras.argv
        );
        assert!(
            !extras.read.contains(&file),
            "the agent is not given the record"
        );
        assert!(file.is_file());
        // What a restart's prune leaves in the record is what the restarted agent is given.
        std::fs::write(
            &file,
            agora_adapters::inject::shared_json(&[program("docs")]),
        )
        .unwrap();
        assert_eq!(sup.server_flags_from_file(&id, "flaggy"), flags(&["docs"]));
        std::fs::remove_file(&file).unwrap();
        assert!(sup.server_flags_from_file(&id, "flaggy").is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0122 Amendment C: a kind that takes one MCP file gets the one file in place of the worktree file at its launch (one flag,
    /// the file readable by a confined agent), and an agent taken up from the holder, launched first with the worktree file, names the
    /// file kept for it at its first restart, with its mesh server made again from the endpoint it has now. Once the file is gone, the
    /// worktree file again.
    #[test]
    fn a_kind_that_takes_one_mcp_file_names_the_one_file_while_it_is_there() {
        let root = std::env::temp_dir().join(format!("agora-sup-one-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let worktree = root.join("work");
        std::fs::create_dir_all(&worktree).unwrap();
        let file = root.join("shared/agent-1.json");
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"onefile\"\ndisplay_name = \"O\"\nversion = \"1\"\nmin_engine = 22\n[process]\nlaunch = [\"wstack\"]\n\
                 [mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{config_file}\"]\nshared_in_config = true\n",
            )
            .unwrap(),
        );
        let socket = worktree.join("mesh.sock");
        let endpoint = agora_adapters::inject::Endpoint {
            command: PathBuf::from("/opt/agora"),
            socket: socket.clone(),
        };
        let ep = endpoint.clone();
        sup.set_launch_hook(Box::new(move |_| Some(ep.clone())));
        let docs = agora_adapters::inject::SharedServer {
            name: "docs".into(),
            command: "npx".into(),
            args: vec!["docs-server".into()],
            env: Vec::new(),
            url: String::new(),
            headers: Vec::new(),
        };
        let given = vec![docs.clone()];
        let for_hook = file.clone();
        sup.set_shared_hook(Box::new(move |_, _, _, servers, _| {
            assert!(servers, "a kind with shared_in_config takes servers");
            Some(SharedGiven {
                servers_file: for_hook.clone(),
                servers: given.clone(),
                skills_dir: PathBuf::new(),
                skills: Vec::new(),
            })
        }));
        let kept = file.clone();
        sup.set_kept_shared_hook(Box::new(move |_, _| (kept.clone(), PathBuf::new())));
        let id = AgentId::new("agent-1");
        let one = [
            "--mcp-config".to_string(),
            file.to_string_lossy().into_owned(),
        ];
        let in_worktree = [
            "--mcp-config".to_string(),
            worktree
                .join(".agora-mcp.json")
                .to_string_lossy()
                .into_owned(),
        ];

        let extras = sup.inject(&id, "onefile", "p", &worktree, None).unwrap();
        assert_eq!(extras.argv, one, "one flag, naming the one file");
        assert!(extras.read.contains(&file));
        assert!(extras.servers.is_empty());
        assert!(worktree.join(".agora-mcp.json").is_file());

        // A take-up: launched for the endpoint made again, never given shared items anew, so the worktree file first.
        let mut taken = sup
            .extras_for(
                &id,
                "onefile",
                "p",
                &worktree,
                None,
                Some(endpoint.clone()),
                None,
                false,
            )
            .unwrap();
        assert_eq!(taken.argv, in_worktree);
        // The kept file names the mesh server as a node started from another place wrote it.
        let old = agora_adapters::inject::Endpoint {
            command: PathBuf::from("/old/place/agora"),
            socket: socket.clone(),
        };
        std::fs::write(
            &file,
            agora_adapters::inject::config_json(&old, std::slice::from_ref(&docs)),
        )
        .unwrap();
        sup.relaunch_one_file(&id, "onefile", &worktree, &mut taken, true);
        assert_eq!(taken.argv, one, "the kept file at the first restart");
        assert!(taken.read.contains(&file));
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["agora-mesh"]["command"], "/opt/agora");
        assert_eq!(v["mcpServers"]["docs"]["command"], "npx");

        // Gone after a prune that could not write it again: the worktree file, so the agent keeps the mesh.
        std::fs::remove_file(&file).unwrap();
        sup.relaunch_one_file(&id, "onefile", &worktree, &mut taken, false);
        assert_eq!(taken.argv, in_worktree);
        // A kind without the key is never touched.
        let mut other = Extras {
            argv: vec!["--x".into()],
            ..Extras::default()
        };
        sup.relaunch_one_file(&id, "flaggy", &worktree, &mut other, true);
        assert_eq!(other.argv, ["--x"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// #902: an adapter the node gave up on always ends as a failure: its own failing code is kept, a signal (a crash, or SIGKILL from
    /// an out-of-memory killer) becomes the positive code a shell reports (never the negative value a window reads as a stop), and a
    /// status that is not known or says success goes out as exit code 1 without being said as its code.
    #[test]
    fn an_adapter_given_up_on_ends_as_a_failure() {
        let st = |code, signal| ExitStatus { code, signal };
        let wire = |code| st(Some(code), None);
        assert_eq!(gave_up_status(Some(st(Some(3), None))), (wire(3), Some(3)));
        assert_eq!(
            gave_up_status(Some(st(None, Some(9)))),
            (wire(137), Some(137))
        );
        assert_eq!(
            gave_up_status(Some(st(None, Some(15)))),
            (wire(143), Some(143))
        );
        assert_eq!(
            gave_up_status(Some(st(None, Some(11)))),
            (wire(139), Some(139))
        );
        assert_eq!(gave_up_status(Some(st(Some(0), None))), (wire(1), None));
        assert_eq!(gave_up_status(Some(st(None, None))), (wire(1), None));
        assert_eq!(gave_up_status(None), (wire(1), None));
        for (status, _) in [
            gave_up_status(Some(st(None, Some(9)))),
            gave_up_status(None),
        ] {
            assert!(!status.success() && status.code.is_some_and(|c| c > 0));
        }
    }

    /// ADR-0095: `TaskDispatched.agent_skips_permissions` is true for a launch option that skips, the current mode that skips, a boolean
    /// option that skips and is on, or a select whose current choice skips; never for one that is offered but not in use.
    #[test]
    fn an_agent_skips_permissions_by_its_launch_its_mode_or_an_option_in_use() {
        let opt = |id: &str, skips: bool| SessionOption {
            id: id.into(),
            skips_permissions: skips,
            ..SessionOption::default()
        };
        let mut options = SessionOptions {
            modes: vec![opt("build", false), opt("bypass", true)],
            current_mode: "build".into(),
            ..SessionOptions::default()
        };
        let boolean = |current: &str| ConfigOption {
            id: "auto_approve".into(),
            boolean: true,
            current: current.into(),
            skips_permissions: true,
            ..ConfigOption::default()
        };
        let select = |current: &str| ConfigOption {
            id: "approvals".into(),
            current: current.into(),
            choices: vec![opt("ask", false), opt("turbo", true)],
            ..ConfigOption::default()
        };
        assert!(!skips_now(false, &options, &[]));
        assert!(skips_now(true, &options, &[]));
        assert!(!skips_now(
            false,
            &options,
            &[boolean("false"), select("ask")]
        ));
        assert!(skips_now(false, &options, &[boolean("true")]));
        assert!(skips_now(false, &options, &[select("turbo")]));
        options.current_mode = "bypass".into();
        assert!(skips_now(false, &options, &[]));
        // A mode no longer offered (the id does not match one of the list) does not count.
        options.current_mode = String::new();
        assert!(!skips_now(false, &options, &[]));
    }

    /// P2-16: what an adapter agent has in use is judged against the `skip_permissions` policy as a switch is: `forbid` refuses a
    /// mode or a config option in use that skips (a boolean on, a select's choice), `confined_only` unless the launch was recorded
    /// as confined (an unknown one is refused), `allow` never; nothing in use that skips is never refused, nor an option offered and
    /// not in use. The judge takes the bounded report, so the node's own rule (`perm`) counts as well as the adapter's word.
    #[test]
    fn what_an_agent_has_in_use_is_refused_as_a_switch_to_it_would_be() {
        fn judge(
            p: SkipPermissions,
            c: Confinement,
            o: &SessionOptions,
            cfg: &[ConfigOption],
        ) -> Option<(&'static str, &'static str)> {
            skip_in_use_refused(p, c, o, cfg).map(|v| (v.policy, v.setting))
        }
        use Confinement::{Confined, Unconfined, Unknown};
        use SkipPermissions::{Allow, ConfinedOnly, Forbid};
        let opt = |id: &str, skips: bool| SessionOption {
            id: id.into(),
            name: id.into(),
            skips_permissions: skips,
            ..SessionOption::default()
        };
        let modes = |current: &str| SessionOptions {
            modes: vec![opt("default", false), opt("bypassPermissions", true)],
            current_mode: current.into(),
            ..SessionOptions::default()
        };
        let boolean = |current: &str| ConfigOption {
            id: "auto_approve".into(),
            boolean: true,
            current: current.into(),
            skips_permissions: true,
            ..ConfigOption::default()
        };
        let asks = modes("default");
        let skips = modes("bypassPermissions");
        for c in [Confined, Unconfined, Unknown] {
            assert_eq!(judge(Forbid, c, &skips, &[]), Some(("forbid", "mode")));
            assert_eq!(judge(Allow, c, &skips, &[]), None);
            assert_eq!(judge(Forbid, c, &asks, &[]), None);
        }
        assert_eq!(judge(ConfinedOnly, Confined, &skips, &[]), None);
        for c in [Unconfined, Unknown] {
            assert_eq!(
                judge(ConfinedOnly, c, &skips, &[]),
                Some(("confined_only", "mode"))
            );
        }
        // A config option in use: a boolean that is on, a select whose choice skips (flagged by the node's rule, not the adapter's).
        assert_eq!(
            judge(Forbid, Unknown, &asks, &[boolean("true")]),
            Some(("forbid", "config"))
        );
        assert_eq!(judge(Forbid, Unknown, &asks, &[boolean("false")]), None);
        // A boolean whose protective value is ON (`ask_for_approval`): off skips, on does not, as a switch to either is judged; one
        // whose words do not say which value protects counts as skipping at both, as a switch does.
        let named = |id: &str, current: &str| {
            bounded_config(vec![ConfigOption {
                id: id.into(),
                name: id.into(),
                category: "mode".into(),
                boolean: true,
                current: current.into(),
                ..ConfigOption::default()
            }])
        };
        assert_eq!(
            judge(Forbid, Unknown, &asks, &named("ask_for_approval", "false")),
            Some(("forbid", "config"))
        );
        assert_eq!(
            judge(Forbid, Unknown, &asks, &named("ask_for_approval", "true")),
            None
        );
        for v in ["true", "false"] {
            assert_eq!(
                judge(Forbid, Unknown, &asks, &named("permissions", v)),
                Some(("forbid", "config")),
                "{v}"
            );
        }
        // A plain boolean that is not about permissions is never refused.
        let plain = bounded_config(vec![ConfigOption {
            id: "extended".into(),
            name: "Extended thinking".into(),
            category: "thought_level".into(),
            boolean: true,
            current: "true".into(),
            ..ConfigOption::default()
        }]);
        assert_eq!(judge(Forbid, Unknown, &asks, &plain), None);
        let select = |current: &str| {
            bounded_config(vec![config("approvals", "mode", current, &["ask", "yolo"])])
        };
        assert_eq!(
            judge(Forbid, Unknown, &asks, &select("yolo")),
            Some(("forbid", "config"))
        );
        assert_eq!(judge(Forbid, Unknown, &asks, &select("ask")), None);
        // A mode the adapter did not flag, read by the node's own rule once bounded as a report is.
        let reported = bounded_options(SessionOptions {
            modes: vec![opt("default", false), opt("yolo", false)],
            current_mode: "yolo".into(),
            ..SessionOptions::default()
        });
        assert_eq!(
            judge(Forbid, Unknown, &reported, &[]),
            Some(("forbid", "mode"))
        );
        // The mode comes first when both skip.
        assert_eq!(
            judge(Forbid, Unknown, &skips, &[boolean("true")]),
            Some(("forbid", "mode"))
        );
        // Security review of #1244, F2: an id in use that is not in the report's list is judged on the id alone (never dropped as
        // unknown), as is a select's value that is not one of its choices; the model in use as a model switch is; the verdict names
        // the id.
        let unlisted = |current: &str| SessionOptions {
            modes: vec![opt("default", false)],
            current_mode: current.into(),
            ..SessionOptions::default()
        };
        assert_eq!(
            judge(Forbid, Unknown, &unlisted("yolo"), &[]),
            Some(("forbid", "mode"))
        );
        assert_eq!(
            judge(Forbid, Unknown, &unlisted("turbo"), &[]),
            Some(("forbid", "mode"))
        );
        assert_eq!(judge(Forbid, Unknown, &unlisted("plan"), &[]), None);
        let off_list = vec![config("approvals", "mode", "yolo", &["ask"])];
        assert_eq!(
            judge(Forbid, Unknown, &asks, &off_list),
            Some(("forbid", "config"))
        );
        let model = SessionOptions {
            models: vec![opt("claude-x", false), opt("yolo-fast", false)],
            current_model: "yolo-fast".into(),
            ..asks.clone()
        };
        assert_eq!(
            judge(Forbid, Unknown, &model, &[]),
            Some(("forbid", "model"))
        );
        let plain_model = SessionOptions {
            current_model: "auto".into(),
            ..model.clone()
        };
        assert_eq!(judge(Forbid, Unknown, &plain_model, &[]), None);
        assert_eq!(
            skip_in_use_refused(Forbid, Unknown, &unlisted("yolo"), &[]).map(|v| v.option),
            Some("yolo".to_string())
        );
    }

    #[test]
    fn claude_code_session_markers_are_left_out_only_when_the_node_runs_inside_a_session() {
        let names = |l: &[&str]| {
            l.iter()
                .map(std::ffi::OsString::from)
                .collect::<Vec<_>>()
                .into_iter()
        };
        assert!(inherited_session_markers(names(&["PATH", "CLAUDE_CODE_USE_BEDROCK"])).is_empty());
        for marker in ["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION"] {
            let removed = inherited_session_markers(names(&["PATH", marker]));
            assert!(agora_platform::env_removed("CLAUDECODE".as_ref(), &removed));
            assert!(agora_platform::env_removed(
                "CLAUDE_CODE_CHILD_SESSION".as_ref(),
                &removed
            ));
            assert!(agora_platform::env_removed(
                "CLAUDE_CODE_ENTRYPOINT".as_ref(),
                &removed
            ));
            assert!(!agora_platform::env_removed("PATH".as_ref(), &removed));
            assert!(!agora_platform::env_removed(
                "CLAUDE_CONFIG_DIR".as_ref(),
                &removed
            ));
        }
    }

    #[test]
    fn a_grant_needs_an_agent_program_from_launch_acp_or_adapter() {
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        let head = |k: &str| {
            format!("kind = \"{k}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n")
        };
        let mcp = "[mcp]\nmethod = \"cli_flag\"\nflag = [\"--mcp\", \"{config_file}\"]\n";
        let cases = [
            (
                "agent",
                format!("{}[process]\nlaunch = [\"claude\"]\n{mcp}", head("agent")),
                true,
            ),
            (
                "bare",
                format!("{}[process]\nlaunch = [\"claude\"]\n", head("bare")),
                false,
            ),
            (
                "pyl",
                format!(
                    "{}[process]\nlaunch = [\"/usr/bin/python3.12\", \"x.py\"]\n{mcp}",
                    head("pyl")
                ),
                false,
            ),
            (
                "acp-ok",
                format!(
                    "{}[structured]\nacp = {{ argv = [\"opencode\", \"acp\"] }}\n",
                    head("acp-ok")
                ),
                true,
            ),
            (
                "acp-py",
                format!(
                    "{}[structured]\nacp = {{ argv = [\"python3\", \"a.py\"] }}\n",
                    head("acp-py")
                ),
                false,
            ),
            (
                "acp-env",
                format!(
                    "{}[structured]\nacp = {{ argv = [\"env\", \"-S\", \"x\"] }}\n",
                    head("acp-env")
                ),
                false,
            ),
            (
                "ad-ok",
                format!(
                    "{}[adapter]\ncommand = [\"agora-adapter-x\"]\n",
                    head("ad-ok")
                ),
                true,
            ),
            (
                "ad-bash",
                format!(
                    "{}[adapter]\ncommand = [\"C:\\\\Tools\\\\BASH.EXE\", \"-c\"]\n",
                    head("ad-bash")
                ),
                false,
            ),
            (
                "ad-npx",
                format!(
                    "{}[adapter]\ncommand = [\"npx\", \"pkg\"]\n",
                    head("ad-npx")
                ),
                false,
            ),
        ];
        for (kind, src, _) in &cases {
            sup.register(Manifest::parse(src).unwrap_or_else(|e| panic!("{kind}: {e:?}")));
        }
        for (kind, _, want) in &cases {
            assert_eq!(sup.grantable(kind), *want, "{kind}");
        }
        for p in [
            "pypy3", "PWSH.exe", "wsl.exe", "uvx", "bunx", "nohup", "setsid", "xargs", "stdbuf",
            "cmd.cmd", "node22",
        ] {
            assert!(runs_anything(p), "{p}");
        }
        for p in ["claude", "codex", "wstack", "opencode"] {
            assert!(!runs_anything(p), "{p}");
        }
    }

    /// ADR-0101, Codex review of PR #1007: "always" (and, behind an ACP bridge that did not declare `approval_scopes`, a single Allow)
    /// under `skip_permissions = confined_only` follows how the agent's own process was launched, never the node's sandbox setting
    /// now: an adapter the holder runs is unconfined (also once a node that confines took it up), and a launch with nothing recorded
    /// fails closed.
    #[test]
    fn always_follows_the_agents_own_launch_never_the_nodes_sandbox_setting() {
        use crate::launch_options::SkipPermissions as S;
        use Confinement as C;
        for (policy, confinement, want) in [
            (S::Allow, C::Confined, true),
            (S::Allow, C::Unconfined, true),
            (S::Allow, C::Unknown, true),
            (S::ConfinedOnly, C::Confined, true),
            (S::ConfinedOnly, C::Unconfined, false),
            (S::ConfinedOnly, C::Unknown, false),
            (S::Forbid, C::Confined, false),
            (S::Forbid, C::Unconfined, false),
            (S::Forbid, C::Unknown, false),
        ] {
            assert_eq!(
                always_by_policy(policy, confinement),
                want,
                "{policy:?} {confinement:?}"
            );
        }

        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(
                "kind = \"acp\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = { argv = [\"opencode\", \"acp\"] }\n",
            )
            .unwrap(),
        );
        // The node confines agents now (the old check read only this), and its policy allows "always" only for a confined agent.
        sup.set_sandbox(crate::sandbox::SandboxPolicy {
            level: crate::sandbox::Level::Worktree,
            ..Default::default()
        });
        sup.set_skip_permissions(S::ConfinedOnly);
        let id = AgentId::new("agent-1");
        sup.restore(Restore {
            account: None,
            picked: false,
            id: id.clone(),
            kind: "acp".into(),
            project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            folder: std::env::temp_dir(),
            directory: true,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        assert!(sup.adapters[&id].behind_acp_bridge());
        let terms = |sup: &Supervisor| {
            let decide = sup.approval_decide(&id);
            (sup.approval_raise_terms(&id), decide.always, decide.once)
        };
        // Restored, nothing launched yet: unknown, refused.
        assert_eq!(sup.confinement(&id), Some(C::Unknown));
        assert_eq!(terms(&sup), (Some((false, false)), false, false));
        // Taken up from the holder (unconfined by design) by this confining node: neither "always" nor, behind a bridge from before
        // ADR-0101, a single Allow.
        sup.adapters.get_mut(&id).unwrap().confinement = C::Unconfined;
        assert_eq!(terms(&sup), (Some((false, false)), false, false));
        sup.adapters.get_mut(&id).unwrap().capabilities = vec!["approval_scopes".into()];
        assert_eq!(terms(&sup), (Some((true, false)), false, true));
        // Launched confined by this node: allowed.
        sup.adapters.get_mut(&id).unwrap().confinement = C::Confined;
        assert_eq!(terms(&sup), (Some((true, true)), true, true));
        sup.adapters.get_mut(&id).unwrap().capabilities.clear();
        assert_eq!(terms(&sup), (Some((false, true)), false, true));
    }

    /// ADR-0047 decision 1: `confined_only` judges a launch option by the starting agent's own level (its kind's and its project's
    /// lines), never the node's default: allowed for a kind or project confined by a line, refused for another kind with none.
    #[test]
    fn confined_only_follows_the_agents_own_level_by_project_and_kind() {
        use crate::sandbox::{Level, Sandboxes};
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        for kind in ["k", "j"] {
            sup.register(
                Manifest::parse(&format!(
                    "kind = \"{kind}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"k\"]\n\
                     [[launch.option]]\nid = \"skip\"\nlabel = \"option-skip\"\nargs = [\"--yes\"]\nskips_permissions = true\n"
                ))
                .unwrap(),
            );
        }
        sup.set_skip_permissions(SkipPermissions::ConfinedOnly);
        let mut levels = Sandboxes::default();
        levels.set_kind("k", Level::Worktree);
        levels.set_project("confined", Level::Worktree);
        if !levels.for_agent("p", "k").enforceable() {
            eprintln!("skipped: no confinement on this machine");
            return;
        }
        sup.set_sandbox(levels);
        let skip = ["skip".to_string()];
        assert!(
            sup.checked_options("p", "k", &skip).is_ok(),
            "a kind confined by its line"
        );
        assert!(
            sup.checked_options("confined", "j", &skip).is_ok(),
            "a project confined by its line"
        );
        assert!(matches!(
            sup.checked_options("p", "j", &skip),
            Err(SupervisorError::OptionForbidden(k, o, "confined_only")) if k == "j" && o == "skip"
        ));
    }

    /// ADR-0047 decision 1 (maintainer, 2026-11-30): with a policy file the node cannot read, no agent starts, of any kind, and no
    /// launch happens (a restart after a crash goes through the same spawn), said as `node.policy_denied {rule: policy_unreadable}`.
    #[test]
    fn an_unreadable_policy_refuses_every_start_and_launch() {
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\n",
            )
            .unwrap(),
        );
        sup.set_sandbox(crate::sandbox::Sandboxes::default());
        assert!(
            sup.refuse_unconfinable("p", "k").is_ok(),
            "a readable policy"
        );
        sup.set_sandbox(crate::sandbox::Sandboxes::unreadable());
        let refused = sup.refuse_unconfinable("p", "k");
        assert!(
            matches!(&refused, Err(SupervisorError::PolicyUnreadable(k)) if k == "k"),
            "{refused:?}"
        );
        let e = refused.unwrap_err().to_protocol();
        assert_eq!(e.code, ErrorCode::NodePolicyDenied);
        assert_eq!(
            (e.params.get("rule"), e.params.get("kind")),
            (Some(&"policy_unreadable".into()), Some(&"k".into()))
        );
        let spawned = sup.spawn_terminal(
            &AgentId::new("agent-1"),
            "p",
            "k",
            &["k".to_string()],
            &std::env::temp_dir(),
            &Extras::default(),
            None,
        );
        assert!(
            matches!(spawned, Err(SupervisorError::PolicyUnreadable(_))),
            "a launch"
        );
    }

    /// #1009: a running adapter agent under `skip_permissions = confined_only` that offers a mode (`bypass`), a model (`yolo`) and a
    /// config value (`approvals` = `turbo`) that make it act without asking, beside ones that ask. No adapter process: nothing is
    /// called (a call that passed every check ends in `call_of`'s `NotFound`).
    fn switch_rig() -> (Supervisor, AgentId) {
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(
                "kind = \"acp\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = { argv = [\"opencode\", \"acp\"] }\n",
            )
            .unwrap(),
        );
        sup.set_skip_permissions(crate::launch_options::SkipPermissions::ConfinedOnly);
        let id = AgentId::new("agent-1");
        sup.restore(Restore {
            account: None,
            picked: false,
            id: id.clone(),
            kind: "acp".into(),
            project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            folder: std::env::temp_dir(),
            directory: true,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        let opt = |id: &str, skips: bool| SessionOption {
            id: id.into(),
            skips_permissions: skips,
            ..SessionOption::default()
        };
        let e = sup.adapters.get_mut(&id).unwrap();
        e.running = true;
        e.capabilities = vec!["set_mode".into(), "set_model".into(), "config".into()];
        e.options = SessionOptions {
            modes: vec![opt("default", false), opt("bypass", true)],
            models: vec![opt("careful", false), opt("yolo", true)],
            current_mode: "default".into(),
            current_model: "careful".into(),
        };
        e.rich.config = vec![ConfigOption {
            id: "approvals".into(),
            current: "ask".into(),
            choices: vec![opt("ask", false), opt("turbo", true)],
            ..ConfigOption::default()
        }];
        (sup, id)
    }

    /// #1009: the agent's recorded launch and the node's sandbox setting now. The refused cases are an agent the holder runs
    /// (unconfined) and one with nothing recorded, each under a node that confines now (what the check read before: it said
    /// confined); the allowed case is a launch recorded as confined under a node that no longer confines (the check before said not).
    fn launched(
        sup: &mut Supervisor,
        id: &AgentId,
        confinement: Confinement,
        level: crate::sandbox::Level,
    ) {
        sup.adapters.get_mut(id).unwrap().confinement = confinement;
        sup.set_sandbox(crate::sandbox::SandboxPolicy {
            level,
            ..Default::default()
        });
    }

    const NOT_CONFINED: [Confinement; 2] = [Confinement::Unconfined, Confinement::Unknown];

    fn forbidden_by_confined_only(r: &SupervisorError, option: &str) -> bool {
        matches!(r, SupervisorError::OptionForbidden(k, o, "confined_only") if k == "acp" && o == option)
    }

    /// #1009: `AgentSetMode` of a mode that skips follows `confined_only` by the agent's own launch (as "always" does, ADR-0101
    /// section 7 item 7), never the node's sandbox setting: refused for an agent the holder runs or one with nothing recorded, asked
    /// about for one launched confined. A mode that asks is never held to the policy.
    #[test]
    fn a_mode_switch_under_confined_only_follows_the_agents_own_launch() {
        use crate::sandbox::Level;
        let (mut sup, id) = switch_rig();
        for confinement in NOT_CONFINED {
            launched(&mut sup, &id, confinement, Level::Worktree);
            match sup.prepare_set_option(&id, OptionKind::Mode, "bypass") {
                Err(e) => assert!(
                    forbidden_by_confined_only(&e, "bypass"),
                    "{confinement:?}: {e:?}"
                ),
                Ok(Prepared::Ask(_)) => {
                    panic!("{confinement:?}: a mode that skips was asked about, not refused")
                }
                Ok(Prepared::Call(_)) => panic!("{confinement:?}: a mode that skips was applied"),
            }
            assert!(!matches!(
                sup.prepare_set_option(&id, OptionKind::Mode, "default"),
                Err(SupervisorError::OptionForbidden(..)) | Ok(Prepared::Ask(_))
            ));
        }
        launched(&mut sup, &id, Confinement::Confined, Level::Off);
        match sup.prepare_set_option(&id, OptionKind::Mode, "bypass") {
            Ok(Prepared::Ask(ask)) => {
                assert_eq!((ask.kind, ask.value.as_str()), (SkipKind::Mode, "bypass"))
            }
            Ok(Prepared::Call(_)) => panic!("a mode that skips was applied"),
            Err(e) => panic!("a confined agent's mode was refused: {e:?}"),
        }
    }

    /// #1009: `AgentSetConfig` of a value that skips, as the mode switch above; a value that asks is never held to the policy.
    #[test]
    fn a_config_switch_under_confined_only_follows_the_agents_own_launch() {
        use crate::sandbox::Level;
        let (mut sup, id) = switch_rig();
        for confinement in NOT_CONFINED {
            launched(&mut sup, &id, confinement, Level::Worktree);
            match sup.prepare_set_config(&id, "approvals", "turbo") {
                Err(e) => assert!(
                    forbidden_by_confined_only(&e, "approvals"),
                    "{confinement:?}: {e:?}"
                ),
                Ok(Prepared::Ask(_)) => panic!(
                    "{confinement:?}: a config value that skips was asked about, not refused"
                ),
                Ok(Prepared::Call(_)) => {
                    panic!("{confinement:?}: a config value that skips was applied")
                }
            }
            assert!(!matches!(
                sup.prepare_set_config(&id, "approvals", "ask"),
                Err(SupervisorError::OptionForbidden(..)) | Ok(Prepared::Ask(_))
            ));
        }
        launched(&mut sup, &id, Confinement::Confined, Level::Off);
        match sup.prepare_set_config(&id, "approvals", "turbo") {
            Ok(Prepared::Ask(ask)) => assert_eq!(
                (ask.kind, ask.option_id.as_str(), ask.value.as_str()),
                (SkipKind::Config, "approvals", "turbo")
            ),
            Ok(Prepared::Call(_)) => panic!("a config value that skips was applied"),
            Err(e) => panic!("a confined agent's config value was refused: {e:?}"),
        }
    }

    /// #1009: `AgentSetModel` of a model that skips: refused by `confined_only` for an agent the holder runs or one with nothing
    /// recorded; for one launched confined the policy says nothing and the model stays unconfirmed (it has no approval card).
    #[test]
    fn a_model_switch_under_confined_only_follows_the_agents_own_launch() {
        use crate::sandbox::Level;
        let (mut sup, id) = switch_rig();
        for confinement in NOT_CONFINED {
            launched(&mut sup, &id, confinement, Level::Worktree);
            match sup.prepare_set_option(&id, OptionKind::Model, "yolo") {
                Err(e) => assert!(
                    forbidden_by_confined_only(&e, "yolo"),
                    "{confinement:?}: {e:?}"
                ),
                Ok(_) => panic!("{confinement:?}: a model that skips was not refused"),
            }
        }
        launched(&mut sup, &id, Confinement::Confined, Level::Off);
        match sup.prepare_set_option(&id, OptionKind::Model, "yolo") {
            Err(SupervisorError::OptionUnconfirmed(k, o)) if k == "acp" && o == "yolo" => {}
            Err(e) => panic!("a confined agent's model was refused by the policy: {e:?}"),
            Ok(_) => panic!("a model that skips was applied"),
        }
    }

    /// #1009: an approved mode or config switch is checked again when the approval arrives, by the agent's launch as it is then: refused
    /// for an agent the holder runs or one with nothing recorded, applied (here: on to the call) for one launched confined.
    #[test]
    fn an_approved_switch_under_confined_only_follows_the_agents_own_launch() {
        use crate::sandbox::Level;
        let (mut sup, id) = switch_rig();
        let epoch = sup.adapters[&id].rich.epoch;
        let ask = |kind: SkipKind, option_id: &str, value: &str| SkipAsk {
            agent: id.clone(),
            agent_kind: "acp".into(),
            folder: String::new(),
            kind,
            option_id: option_id.into(),
            option_name: String::new(),
            value: value.into(),
            value_name: String::new(),
            epoch,
        };
        // With the id the refusal names: a mode's id, a config option's own (#1033).
        let asks = [
            (ask(SkipKind::Mode, "mode", "bypass"), "bypass"),
            (ask(SkipKind::Config, "approvals", "turbo"), "approvals"),
        ];
        for confinement in NOT_CONFINED {
            launched(&mut sup, &id, confinement, Level::Worktree);
            for (ask, refused) in &asks {
                match sup.prepare_skip_apply(ask) {
                    Err(e) => assert!(
                        forbidden_by_confined_only(&e, refused),
                        "{confinement:?} {:?}: {e:?}",
                        ask.kind
                    ),
                    Ok(_) => panic!(
                        "{confinement:?} {:?}: an approved switch that skips was applied",
                        ask.kind
                    ),
                }
            }
        }
        launched(&mut sup, &id, Confinement::Confined, Level::Off);
        for (ask, _) in &asks {
            match sup.prepare_skip_apply(ask) {
                Err(SupervisorError::NotFound(_)) => {}
                Err(e) => panic!(
                    "{:?}: a confined agent's approved switch was refused: {e:?}",
                    ask.kind
                ),
                Ok(_) => panic!("an entry without an adapter process was called"),
            }
        }
    }

    /// P2-16 (TURN_SETTLE, review of e24b873f): a prompt held for its settle is the turn: a cancel of that turn drops it unsent (with or
    /// without the queue) and frees the turn, a cancel of an older turn leaves it, and a node letting go of its agents ends it as not
    /// sent, with its notice, rather than losing it.
    #[test]
    fn a_prompt_held_for_its_settle_is_dropped_by_a_cancel_and_when_the_node_lets_go() {
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(
                "kind = \"acp\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = { argv = [\"opencode\", \"acp\"] }\n",
            )
            .unwrap(),
        );
        let id = AgentId::new("agent-1");
        sup.restore(Restore {
            account: None,
            picked: false,
            id: id.clone(),
            kind: "acp".into(),
            project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            folder: std::env::temp_dir(),
            directory: true,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        let hold = |sup: &mut Supervisor, tag: u64| {
            let e = sup.adapters.get_mut(&id).unwrap();
            e.running = true;
            e.rich.busy(Instant::now(), false);
            let generation = e.rich.generation;
            e.settling = Some((
                (
                    Queued {
                        images: Vec::new(),
                        text: "next".into(),
                        tag,
                    },
                    generation,
                ),
                Instant::now() + TURN_SETTLE,
            ));
            generation
        };
        let generation = hold(&mut sup, 7);
        assert!(sup
            .adapter_turn_cancelled(&id, generation - 1, &[])
            .is_empty());
        assert!(
            sup.adapters[&id].settling.is_some(),
            "an older turn's cancel"
        );
        assert_eq!(sup.adapter_turn_cancelled(&id, generation, &[]), vec![7]);
        assert!(sup.adapters[&id].settling.is_none());
        assert!(matches!(sup.adapters[&id].rich.turn, Turn::Idle));
        // t-15581: cancelling a settling prompt with drop_queue=false advances the next queued prompt instead of wedging on Idle.
        let generation = hold(&mut sup, 10);
        sup.adapters
            .get_mut(&id)
            .unwrap()
            .rich
            .queue
            .push_back(Queued {
                images: Vec::new(),
                text: "after".into(),
                tag: 11,
            });
        assert_eq!(sup.adapter_turn_cancelled(&id, generation, &[]), vec![10]);
        assert!(matches!(sup.adapters[&id].rich.turn, Turn::Busy { .. }));
        assert_eq!(
            sup.adapters[&id].settling.as_ref().map(|((q, _), _)| q.tag),
            Some(11)
        );
        assert!(sup.adapters[&id].rich.queue.is_empty());
        let next_gen = sup.adapters[&id].rich.generation;
        assert_eq!(sup.adapter_turn_cancelled(&id, next_gen, &[]), vec![11]);
        assert!(sup.adapters[&id].settling.is_none());
        assert!(matches!(sup.adapters[&id].rich.turn, Turn::Idle));
        let generation = hold(&mut sup, 8);
        assert_eq!(sup.adapter_turn_cancelled(&id, generation, &[8]), vec![8]);
        hold(&mut sup, 9);
        let mut events = Vec::new();
        sup.poll_adapters(Instant::now(), &mut events, true);
        assert!(sup.adapters[&id].settling.is_none());
        assert!(
            events.iter().any(|e| matches!(e, SupervisorEvent::PromptsDropped { agent, tags } if agent == &id && tags == &[9])),
            "{events:?}"
        );
        // t-17018: one that is in the prompts' file is not dropped: it waits there, not marked as going, for the next node.
        let data = std::env::temp_dir().join(format!("agora-settling-kept-{}", std::process::id()));
        let kept = Arc::new(crate::kept_prompts::KeptPrompts::new(data.clone()));
        kept.wait(
            &id,
            [7; 16],
            crate::kept_prompts::Prompt {
                tag: 12,
                at_ms: 1,
                text: "next".into(),
                images: Vec::new(),
                going: false,
                image_gone: false,
            },
        );
        kept.save(&id).unwrap();
        sup.set_kept_prompts(Some(kept));
        hold(&mut sup, 12);
        events.clear();
        sup.poll_adapters(Instant::now(), &mut events, true);
        assert!(events.is_empty(), "{events:?}");
        let found = crate::kept_prompts::KeptPrompts::new(data.clone()).take_up(&id, [7; 16]);
        assert_eq!(
            found
                .prompts
                .iter()
                .map(|p| (p.tag, p.going))
                .collect::<Vec<_>>(),
            [(12, false)]
        );
        let _ = std::fs::remove_dir_all(data);
    }

    /// t-17692: the prompts a cancel throws away stay where they are while the adapter is asked, whatever turn begins meanwhile, and are gone
    /// with its answer. One typed after the cancel is not among them. After a cancel that failed they go out as before.
    #[test]
    fn what_a_cancel_throws_away_does_not_go_out_while_the_adapter_is_asked() {
        let root = std::env::temp_dir().join(format!("agora-cancel-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        let cmd = vec![
            crate::supervisor::fake_agent_bin::path(),
            "--adapter".to_string(),
            "--turns".to_string(),
        ];
        sup.register(
            Manifest::parse(&format!(
                "kind = \"fa\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {}\n",
                serde_json::to_string(&cmd).unwrap()
            ))
            .unwrap(),
        );
        let t0 = Instant::now();
        let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
        let id = sup
            .start_in_directory(
                &StartRequest {
                    kind: "fa".into(),
                    checkout: root.clone(),
                    worktree_root: root.clone(),
                    name: "drop".into(),
                    base: None,
                },
                project,
                t0,
            )
            .unwrap();
        let mut events = Vec::new();
        while !sup.adapters[&id].state_reported {
            assert!(t0.elapsed() < Duration::from_secs(60), "no first state");
            std::thread::sleep(Duration::from_millis(5));
            sup.poll_adapters(t0, &mut events, false);
        }
        let going = |events: &[SupervisorEvent]| -> Vec<u64> {
            let tags = events.iter().filter_map(|e| match e {
                SupervisorEvent::PromptSending { tag, .. } => Some(*tag),
                _ => None,
            });
            tags.collect()
        };
        for fails in [false, true] {
            events.clear();
            let e = sup.adapters.get_mut(&id).unwrap();
            e.rich.busy(t0, true);
            let session = e.session_id.clone();
            for tag in [2, 3] {
                let waits = sup.adapter_submit(&id, "wait", |_| tag).unwrap();
                assert!(matches!(waits, Submit::Queued { .. }));
            }
            let (call, waiting) = sup.prepare_cancel_turn(&id, true).unwrap();
            assert_eq!(waiting, [2, 3]);
            // The turn ends before the cancel is answered, and the first one's turn has come long ago.
            sup.adapters.get_mut(&id).unwrap().replayed = vec![AdapterEvent::State {
                session_id: session,
                state: AgentState::Idle,
                message: String::new(),
            }];
            for n in 0..4 {
                sup.poll_adapters(t0 + TURN_SETTLE * n, &mut events, false);
            }
            assert_eq!(going(&events), [0u64; 0], "fails={fails}");
            assert_ne!(call.generation(), sup.adapters[&id].rich.generation);
            assert!(matches!(
                sup.adapter_submit(&id, "typed after", |_| 4).unwrap(),
                Submit::Queued { .. }
            ));
            let dropped = if fails {
                sup.adapter_cancel_failed(&id, &waiting);
                Vec::new()
            } else {
                sup.adapter_turn_cancelled(&id, call.generation(), &waiting)
            };
            assert!(sup.adapters[&id].dropping.is_empty());
            sup.poll_adapters(t0 + TURN_SETTLE * 10, &mut events, false);
            let e = sup.adapters.get_mut(&id).unwrap();
            let left: Vec<u64> = e.rich.queue.drain(..).map(|q| q.tag).collect();
            if fails {
                assert_eq!((going(&events), left), (vec![2], vec![3, 4]));
            } else {
                assert_eq!(dropped, [2, 3]);
                sup.poll_adapters(Instant::now() + TURN_SETTLE * 2, &mut events, false);
                assert_eq!((going(&events), left), (vec![4], vec![]));
            }
        }
        let _ = sup.stop(&id);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-15581: state transitions from an adapter while an unsent prompt sits in `TURN_SETTLE` must not mark that prompt's turn
    /// `seen_working`, finish it before it is sent, or let a later prompt overtake it.
    #[test]
    fn state_events_during_turn_settle_preserve_prompt_order() {
        let root = std::env::temp_dir().join(format!("agora-settle-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        let cmd = vec![
            crate::supervisor::fake_agent_bin::path(),
            "--adapter".to_string(),
        ];
        sup.register(
            Manifest::parse(&format!(
                "kind = \"fa\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {}\n",
                serde_json::to_string(&cmd).unwrap()
            ))
            .unwrap(),
        );
        let t0 = Instant::now();
        let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
        let id = sup
            .start_in_directory(
                &StartRequest {
                    kind: "fa".into(),
                    checkout: root.clone(),
                    worktree_root: root.clone(),
                    name: "settle".into(),
                    base: None,
                },
                project,
                t0,
            )
            .unwrap();
        // The agent says that it is idle once its session is open. Read before anything is held: read right behind a Working below, it would
        // end that turn and hold P2 anew.
        let mut events = Vec::new();
        while !sup.adapters[&id].state_reported {
            assert!(t0.elapsed() < Duration::from_secs(60), "no first state");
            std::thread::sleep(Duration::from_millis(5));
            sup.poll_adapters(t0, &mut events, false);
        }
        let e = sup.adapters.get_mut(&id).unwrap();
        if !e.capabilities.iter().any(|c| c == "turns") {
            e.capabilities.push("turns".into());
        }
        let sid = e.session_id.clone();
        e.rich.busy(t0, false);
        let gen = e.rich.generation;
        e.settling = Some((
            (
                Queued {
                    images: Vec::new(),
                    text: "P2".into(),
                    tag: 2,
                },
                gen,
            ),
            t0 + TURN_SETTLE,
        ));
        // Autonomous Working+Idle burst while P2 is still settling must keep P2 settling and keep the turn busy.
        e.replayed = vec![
            AdapterEvent::State {
                session_id: sid.clone(),
                state: AgentState::Working,
                message: String::new(),
            },
            AdapterEvent::State {
                session_id: sid.clone(),
                state: AgentState::Idle,
                message: String::new(),
            },
        ];
        sup.poll_adapters(t0 + Duration::from_millis(50), &mut events, false);
        assert_eq!(
            sup.adapters[&id].settling.as_ref().map(|((q, _), _)| q.tag),
            Some(2),
            "P2 must remain settling after autonomous Working+Idle"
        );
        assert!(matches!(sup.adapters[&id].rich.turn, Turn::Busy { .. }));
        assert!(
            matches!(
                sup.adapter_submit(&id, "P3", |_| 3).unwrap(),
                Submit::Queued { queue_len: 1 }
            ),
            "P3 must queue behind unsent settling P2"
        );
        // Autonomous Working without Idle must return P2 to the front of the queue (ahead of P3) so P2 is not sent into it.
        sup.adapters.get_mut(&id).unwrap().replayed = vec![AdapterEvent::State {
            session_id: sid,
            state: AgentState::Working,
            message: String::new(),
        }];
        sup.poll_adapters(t0 + Duration::from_millis(100), &mut events, false);
        assert!(sup.adapters[&id].settling.is_none());
        assert_eq!(
            sup.adapters[&id]
                .rich
                .queue
                .iter()
                .map(|q| q.tag)
                .collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert!(matches!(
            sup.adapters[&id].rich.turn,
            Turn::Busy {
                seen_working: true,
                ..
            }
        ));
        let _ = sup.stop(&id);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0101, Codex review of PR #1007: a result about the agent's process is applied only to the run the call was made to: a
    /// restart, a resume, an exit or a stop begins another, and the former run's late result does not count for it.
    #[test]
    fn a_late_result_names_the_run_it_was_made_to() {
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(
                "kind = \"acp\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = { argv = [\"opencode\", \"acp\"] }\n",
            )
            .unwrap(),
        );
        let id = AgentId::new("agent-1");
        sup.restore(Restore {
            account: None,
            picked: false,
            id: id.clone(),
            kind: "acp".into(),
            project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            folder: std::env::temp_dir(),
            directory: true,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        let run = sup.adapter_epoch(&id).unwrap();
        // No process runs (restored only): nothing is applied.
        assert!(!sup.runs(&id, run));
        assert!(!sup.runs(&AgentId::new("agent-9"), run));
        // Its process runs: the result applies, also after a turn began meanwhile (a turn changes the call's `generation`, not its run).
        sup.adapters.get_mut(&id).unwrap().running = true;
        assert!(sup.runs(&id, run));
        let before = sup.adapters[&id].rich.generation;
        sup.adapters
            .get_mut(&id)
            .unwrap()
            .rich
            .busy(Instant::now(), false);
        assert_ne!(sup.adapters[&id].rich.generation, before);
        assert!(sup.runs(&id, run));
        // A restart (or an exit, a stop) forgets the former process: its run is over.
        let _ = sup.adapters.get_mut(&id).unwrap().rich.forget();
        assert_ne!(sup.adapter_epoch(&id), Some(run));
        assert!(!sup.runs(&id, run));
        // A resume, likewise.
        let now = sup.adapter_epoch(&id).unwrap();
        assert!(sup.runs(&id, now));
        sup.adapters.get_mut(&id).unwrap().rich.epoch += 1;
        assert!(!sup.runs(&id, now));
        // An exit leaves it not running.
        sup.adapters.get_mut(&id).unwrap().running = false;
        assert!(!sup.runs(&id, now + 1));

        // How the node records an always answer delivered to a run: the agent's mark only while that run is its process. A restart
        // while the answer was on its way: the answer is audited as given, its replacement is not marked.
        let dir = std::env::temp_dir().join(format!("agora-always-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sink = crate::daemon::EventSink::open(&dir, "n1").unwrap();
        let marked = |sink: &crate::daemon::EventSink, approval: &str| {
            let bodies: Vec<_> = sink
                .events_after(0)
                .into_iter()
                .filter_map(|e| e.body)
                .collect();
            let audited = bodies.iter().any(|b| matches!(b, agora_protocol::v1::event::Body::ApprovalResolved(r)
                if r.approval_id == approval && r.scope == agora_protocol::v1::ApprovalScope::Always as i32));
            let mark = bodies.iter().any(|b| {
                matches!(b, agora_protocol::v1::event::Body::AgentAlwaysAllowed(a)
                if a.approval_id == approval && a.agent_id == "agent-1")
            });
            (audited, mark)
        };
        sup.adapters.get_mut(&id).unwrap().running = true;
        let run = sup.adapter_epoch(&id);
        assert!(crate::control::record_always_answer(
            &sup,
            &sink,
            &id,
            run,
            "ap-1",
            "run_command",
            "phone"
        ));
        assert_eq!(marked(&sink, "ap-1"), (true, true));
        let former = sup.adapter_epoch(&id);
        let _ = sup.adapters.get_mut(&id).unwrap().rich.forget();
        assert!(!crate::control::record_always_answer(
            &sup,
            &sink,
            &id,
            former,
            "ap-2",
            "run_command",
            "phone"
        ));
        assert_eq!(marked(&sink, "ap-2"), (true, false));
        // A call that never reached a run marks nothing either.
        assert!(!crate::control::record_always_answer(
            &sup,
            &sink,
            &id,
            None,
            "ap-3",
            "run_command",
            "phone"
        ));
        assert_eq!(marked(&sink, "ap-3"), (true, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn opt(id: &str, skips: bool) -> SessionOption {
        SessionOption {
            id: id.into(),
            name: "n".repeat(300),
            skips_permissions: skips,
            ..SessionOption::default()
        }
    }

    #[test]
    fn reported_options_are_bounded_and_flagged_by_the_adapter_or_the_nodes_own_rule() {
        let mut models: Vec<SessionOption> =
            (0..250).map(|i| opt(&format!("m{i}"), true)).collect();
        models.insert(0, opt(&"x".repeat(OPTION_ID_MAX + 1), false));
        models.push(opt("m1", false));
        let o = bounded_options(SessionOptions {
            modes: vec![
                opt("plan", false),
                opt("yolo", true),
                opt("", false),
                opt("plan", true),
            ],
            models,
            current_mode: "yolo".into(),
            current_model: "gone".into(),
        });
        // `plan` was reported twice: the first one counts (and the adapter's later claim on it does not).
        assert_eq!(
            o.modes
                .iter()
                .map(|m| (m.id.as_str(), m.skips_permissions))
                .collect::<Vec<_>>(),
            [("plan", false), ("yolo", true)],
            "empty and repeated ids are dropped"
        );
        assert_eq!(o.models.len(), OPTIONS_MAX);
        // The adapter's flag is kept for a model too (it can only add protection); text is cut.
        assert!(o
            .models
            .iter()
            .all(|m| m.skips_permissions && m.name.len() <= OPTION_NAME_MAX));
        assert_eq!(
            (o.current_mode.as_str(), o.current_model.as_str()),
            ("yolo", "")
        );
    }

    /// ADR-0090: the node judges by its own rule (`perm`) what an adapter did not flag: a mode it cannot place is flagged, a model that
    /// merely is called `auto` is not, an explicit bypass in a model's name is.
    #[test]
    fn the_node_flags_by_its_own_rule_what_the_adapter_did_not() {
        let named = |id: &str| SessionOption {
            id: id.into(),
            name: id.into(),
            ..SessionOption::default()
        };
        let o = bounded_options(SessionOptions {
            modes: ["default", "plan", "turbo", "bypassPermissions"]
                .map(named)
                .to_vec(),
            models: ["auto", "claude-x", "yolo-fast"].map(named).to_vec(),
            ..SessionOptions::default()
        });
        let flags = |l: &[SessionOption]| l.iter().map(|m| m.skips_permissions).collect::<Vec<_>>();
        assert_eq!(flags(&o.modes), [false, false, true, true]);
        assert_eq!(flags(&o.models), [false, false, true]);
    }

    fn config(id: &str, category: &str, current: &str, choices: &[&str]) -> ConfigOption {
        ConfigOption {
            id: id.into(),
            name: id.into(),
            category: category.into(),
            current: current.into(),
            choices: choices
                .iter()
                .map(|c| SessionOption {
                    id: (*c).into(),
                    name: (*c).into(),
                    ..SessionOption::default()
                })
                .collect(),
            ..ConfigOption::default()
        }
    }

    /// ADR-0090: 64 options of 64 choices, ids that do not fit dropped, a current value that is not a choice dropped, and the node's
    /// own flag: an unknown value of a permission option is flagged, a reasoning level is not; a boolean about approvals is flagged.
    #[test]
    fn reported_config_is_bounded_and_flagged_by_the_nodes_own_rule() {
        let many: Vec<ConfigOption> = (0..100)
            .map(|i| config(&format!("o{i}"), "thought_level", "c0", &["c0"]))
            .collect();
        assert_eq!(bounded_config(many).len(), CONFIG_OPTIONS_MAX);
        let choices: Vec<String> = (0..100).map(|i| format!("c{i}")).collect();
        let refs: Vec<&str> = choices.iter().map(String::as_str).collect();
        let o = bounded_config(vec![
            config("effort", "thought_level", "c1", &refs),
            config(&"x".repeat(OPTION_ID_MAX + 1), "mode", "", &[]),
            config("", "mode", "", &[]),
            config("effort", "thought_level", "c2", &["c2"]),
        ]);
        assert_eq!(
            o.len(),
            1,
            "an overlong, an empty and a repeated id are dropped"
        );
        assert_eq!(o[0].choices.len(), CONFIG_CHOICES_MAX);
        assert_eq!(o[0].current, "c1");
        let o = bounded_config(vec![config("effort", "thought_level", "gone", &["low"])]);
        assert_eq!(
            o[0].current, "",
            "a current value that is not a choice is dropped"
        );

        let o = bounded_config(vec![
            config(
                "approvals",
                "mode",
                "default",
                &["default", "turbo", "plan", "bypass"],
            ),
            config("effort", "thought_level", "low", &["low", "turbo"]),
            ConfigOption {
                boolean: true,
                current: "true".into(),
                ..config("auto_approve", "_custom", "", &[])
            },
            ConfigOption {
                boolean: true,
                current: "maybe".into(),
                ..config("verbose", "_custom", "", &[])
            },
        ]);
        let flags = |c: &ConfigOption| {
            c.choices
                .iter()
                .map(|x| x.skips_permissions)
                .collect::<Vec<_>>()
        };
        assert_eq!(flags(&o[0]), [false, true, false, true]);
        assert_eq!(
            flags(&o[1]),
            [false, false],
            "a reasoning level is not a permission"
        );
        assert!(o[2].skips_permissions && o[2].current == "true");
        assert!(!o[3].skips_permissions && o[3].current == "false");
        // An adapter's own flag is never cleared by the node.
        let mut flagged = config("effort", "thought_level", "low", &["low"]);
        flagged.choices[0].skips_permissions = true;
        assert!(bounded_config(vec![flagged])[0].choices[0].skips_permissions);
    }

    fn queued(r: &mut AdapterRich, text: &str, tag: u64) -> Result<Route, SupervisorError> {
        r.route(true, text, &[], Instant::now(), |_| tag)
    }

    /// The generation of the turn that is open.
    fn gen(r: &AdapterRich) -> u64 {
        r.generation
    }

    fn is_busy(r: &AdapterRich) -> bool {
        matches!(r.turn, Turn::Busy { .. })
    }

    fn tag(n: Option<Next>) -> Option<u64> {
        n.map(|(q, _)| q.tag)
    }

    #[test]
    fn queued_image_prompts_keep_their_own_files_and_order() {
        let mut r = AdapterRich::default();
        let now = Instant::now();
        r.busy(now, true);
        let image = |id| crate::attachments::Image {
            path: PathBuf::from(format!("sample {id}.gif")),
            size: 6,
            mime: "image/gif".into(),
            digest: [id; 32],
        };
        let images = vec![image(1), image(2)];
        assert_eq!(
            r.route(true, "look", &images, now, |_| 1),
            Ok(Route::Queued(1))
        );
        assert_eq!(queued(&mut r, "next", 2), Ok(Route::Queued(2)));
        let (first, _) = r.finish(now).unwrap();
        assert_eq!(first.images, images);
        assert_eq!(first.text, "look");
        assert_eq!(
            crate::attachments::with_paths("look", &first.images),
            r#"look "sample 1.gif" "sample 2.gif""#
        );
        assert!(r.finish(now).unwrap().0.images.is_empty());
    }

    /// t-15494: only a turn that ended with the agent's own answer gives its images, and only its own: not one that failed, stopped, was
    /// cancelled, was never seen working or ended with the process, and never a waiting prompt's.
    #[test]
    fn only_an_answered_turn_gives_its_own_images() {
        let now = Instant::now();
        let image = |id: u8| crate::attachments::Image {
            path: PathBuf::from(format!("{id}.gif")),
            size: 6,
            mime: "image/gif".into(),
            digest: [id; 32],
        };
        let sent = || {
            let mut r = AdapterRich::default();
            r.route(true, "a", &[image(1)], now, |_| 1).unwrap();
            r.route(true, "b", &[image(2)], now, |_| 2).unwrap();
            r
        };
        let idle = |r: &mut AdapterRich| r.read_images(AgentState::Idle, "");
        let none: Vec<PathBuf> = Vec::new();

        let mut r = sent();
        assert_eq!(idle(&mut r), none, "a stray idle, before it worked");
        r.observe(AgentState::Working, now);
        for state in [
            AgentState::Working,
            AgentState::Blocked,
            AgentState::Done,
            AgentState::Unknown,
        ] {
            assert_eq!(r.read_images(state, ""), none);
        }
        assert_eq!(idle(&mut r), [PathBuf::from("1.gif")]);
        assert_eq!(tag(r.observe(AgentState::Idle, now)), Some(2));
        r.observe(AgentState::Working, now);
        assert_eq!(idle(&mut r), [PathBuf::from("2.gif")]);
        assert_eq!(idle(&mut r), none, "given once");

        // The turn's end says why it is no answer; the next turn's images are still its own.
        let mut r = sent();
        r.observe(AgentState::Working, now);
        assert_eq!(r.read_images(AgentState::Idle, "adapter.turn_failed"), none);
        r.observe(AgentState::Idle, now);
        r.observe(AgentState::Working, now);
        assert_eq!(idle(&mut r), [PathBuf::from("2.gif")]);

        // Two prompts in one turn, one of them failed: which one is not known, so nothing goes.
        let mut r = sent();
        r.observe(AgentState::Working, now);
        r.noticed("adapter.turn_failed");
        assert_eq!(idle(&mut r), none);

        let mut r = sent();
        r.observe(AgentState::Working, now);
        r.cancelled(gen(&r), now);
        assert_eq!(idle(&mut r), none, "cancelled");

        let mut r = sent();
        r.observe(AgentState::Working, now);
        r.send_result(false, gen(&r), now);
        assert_eq!(idle(&mut r), none, "its send was not confirmed");

        let mut r = sent();
        r.observe(AgentState::Working, now);
        r.forget();
        r.busy(now, true);
        assert_eq!(idle(&mut r), none, "the process ended");
    }

    /// The first prompt goes at once; later ones wait in order, at most eight, each of at most 64 KiB; an adapter that does not
    /// report its turns is never queued for.
    #[test]
    fn the_queue_takes_eight_in_order_and_only_for_an_adapter_that_reports_its_turns() {
        let mut r = AdapterRich::default();
        assert!(matches!(queued(&mut r, "a", 0), Ok(Route::Send(_))));
        assert!(is_busy(&r));
        for n in 1..=8u64 {
            assert_eq!(queued(&mut r, "q", n), Ok(Route::Queued(n as usize)));
        }
        assert_eq!(
            queued(&mut r, "q", 9),
            Err(SupervisorError::QueueFull(MAX_PROMPT_QUEUE))
        );
        let big = "x".repeat(MAX_QUEUED_PROMPT_BYTES + 1);
        let mut other = AdapterRich::default();
        assert!(matches!(queued(&mut other, "a", 0), Ok(Route::Send(_))));
        assert_eq!(
            queued(&mut other, &big, 1),
            Err(SupervisorError::OptionUnknown("text"))
        );
        assert!(other.queue.is_empty());
        assert_eq!(
            queued(&mut other, &"x".repeat(MAX_QUEUED_PROMPT_BYTES), 2),
            Ok(Route::Queued(1))
        );
        // No `turns`: always sent, never queued, however busy it looks.
        let mut plain = AdapterRich::default();
        for _ in 0..20 {
            assert!(matches!(
                plain.route(false, "x", &[], Instant::now(), |_| 0),
                Ok(Route::Send(_))
            ));
        }
        assert_eq!(plain.turn, Turn::Idle);
    }

    /// (a) A prompt that fails to send leaves nothing stuck: the turn it never began is over and the next prompt goes.
    #[test]
    fn a_prompt_that_fails_to_send_does_not_hold_the_queue() {
        let now = Instant::now();
        let mut r = AdapterRich::default();
        let Ok(Route::Send(g0)) = queued(&mut r, "a", 0) else {
            panic!()
        };
        let _ = queued(&mut r, "b", 1);
        let _ = queued(&mut r, "c", 2);
        // `a` was sent and failed: `b` becomes the turn; it fails too: `c`; it fails: nothing waits, the agent is free.
        let (sent, next) = r.send_result(false, g0, now);
        assert!(!sent);
        let (b, g1) = next.unwrap();
        assert_eq!(b.tag, 1);
        let (_, next) = r.send_result(false, g1, now);
        let (c, g2) = next.unwrap();
        assert_eq!(c.tag, 2);
        let (_, next) = r.send_result(false, g2, now);
        assert!(next.is_none());
        assert_eq!(r.turn, Turn::Idle);
        assert!(
            matches!(queued(&mut r, "d", 3), Ok(Route::Send(_))),
            "later prompts are not left waiting for an idle that never comes"
        );
        // A failure is only about a turn that has not begun.
        r.observe(AgentState::Working, now);
        let _ = queued(&mut r, "e", 4);
        assert!(r.send_result(false, gen(&r), now).1.is_none());
        assert_eq!(r.queue.len(), 1);
        // A send that succeeded changes nothing.
        let (sent, next) = r.send_result(true, 0, now);
        assert!(sent && next.is_none());
    }

    /// (b) An adapter that says `done` or `unknown` instead of `idle` ends the turn too.
    #[test]
    fn done_or_unknown_ends_a_turn_like_idle() {
        let now = Instant::now();
        for ending in [AgentState::Done, AgentState::Unknown] {
            let mut r = AdapterRich::default();
            let _ = queued(&mut r, "a", 0);
            let _ = queued(&mut r, "b", 1);
            // Even before it said `working`: it will not say `idle` any more.
            assert_eq!(tag(r.observe(ending, now)), Some(1), "{ending:?}");
            assert!(is_busy(&r));
            assert!(r.observe(ending, now).is_none());
            assert_eq!(r.turn, Turn::Idle);
        }
    }

    /// (c) A stray `idle`, or a second one, ends nothing and never sends a prompt into a running turn.
    #[test]
    fn a_stray_idle_does_not_pop_a_prompt_into_a_running_turn() {
        let now = Instant::now();
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        let _ = queued(&mut r, "b", 1);
        let _ = queued(&mut r, "c", 2);
        // The startup `idle` that arrives after the prompt was sent: before any `working`.
        assert!(r.observe(AgentState::Idle, now).is_none());
        assert_eq!(r.queue.len(), 2);
        assert!(r.observe(AgentState::Working, now).is_none());
        assert_eq!(
            tag(r.observe(AgentState::Idle, now)),
            Some(1),
            "the turn ended: `b` goes"
        );
        // `b` is the turn now. A second `idle` (a duplicate of the last one) must not release `c`.
        assert!(r.observe(AgentState::Idle, now).is_none());
        assert_eq!(r.queue.len(), 1);
        assert!(r.observe(AgentState::Working, now).is_none());
        assert!(r.observe(AgentState::Blocked, now).is_none());
        assert_eq!(tag(r.observe(AgentState::Idle, now)), Some(2));
        assert!(r.observe(AgentState::Working, now).is_none());
        assert!(r.observe(AgentState::Idle, now).is_none());
        assert_eq!(r.turn, Turn::Idle);
        // An idle agent that gets an `idle` stays idle.
        assert!(r.observe(AgentState::Idle, now).is_none());
    }

    /// t-17018: an agent taken up from the holder is in the turn it was in. One that last said `idle` may have been sent a prompt it has
    /// not said `working` to: a prompt typed now waits until it does, or until the grace has passed.
    #[test]
    fn a_prompt_after_a_take_up_never_goes_into_a_turn_the_earlier_node_began() {
        let t0 = Instant::now();
        let taken = |state: Option<AgentState>, turns: bool| {
            let mut r = AdapterRich::default();
            r.taken_up(state, turns, t0);
            r
        };
        for state in [AgentState::Working, AgentState::Blocked] {
            let mut r = taken(Some(state), true);
            assert!(r.turned);
            assert_eq!(
                queued(&mut r, "a", 0).ok(),
                Some(Route::Queued(1)),
                "{state:?}"
            );
            assert!(r.expire(t0 + Duration::from_secs(3600)).is_none());
            assert_eq!(tag(r.observe(AgentState::Idle, t0)), Some(0), "{state:?}");
            // Should its end never be said (the state read was an old one), the person's Stop ends the wait.
            let mut r = taken(Some(state), true);
            assert!(queued(&mut r, "a", 0).is_ok());
            r.cancelled(r.generation, t0);
            assert_eq!(tag(r.expire(t0 + CANCEL_GRACE)), Some(0), "{state:?}");
            // An adapter that does not report its turns is never waited for, whatever it said last.
            let r = taken(Some(state), false);
            assert_eq!((r.turn, r.turned), (Turn::Idle, false), "{state:?}");
        }
        for state in [None, Some(AgentState::Unknown), Some(AgentState::Idle)] {
            // The turn had begun: its `working` comes, and the prompt waits for its end, however long that takes.
            let mut r = taken(state, true);
            assert!(!r.turned, "no turn is known to have begun");
            assert_eq!(
                queued(&mut r, "a", 0).ok(),
                Some(Route::Queued(1)),
                "{state:?}"
            );
            assert!(r.observe(AgentState::Working, t0).is_none());
            assert!(r.expire(t0 + Duration::from_secs(3600)).is_none());
            assert_eq!(tag(r.observe(AgentState::Idle, t0)), Some(0), "{state:?}");
            // It was at rest: the prompt goes once the grace has passed, and with none the agent is free.
            let mut r = taken(state, true);
            assert_eq!(
                queued(&mut r, "a", 0).ok(),
                Some(Route::Queued(1)),
                "{state:?}"
            );
            assert!(r
                .expire(t0 + IDLE_ONLY_GRACE - Duration::from_millis(1))
                .is_none());
            assert_eq!(tag(r.expire(t0 + IDLE_ONLY_GRACE)), Some(0), "{state:?}");
            let mut r = taken(state, true);
            assert!(r.expire(t0 + IDLE_ONLY_GRACE).is_none());
            assert_eq!(r.turn, Turn::Idle);
            // An adapter that does not report its turns is never waited for.
            assert_eq!(taken(state, false).turn, Turn::Idle);
        }
    }

    /// An adapter that only ever says `idle` (never `working`) does not hold the agent for good: its `idle` ends the turn once the
    /// grace has passed since the prompt, whether it comes late or came early and the clock catches up.
    #[test]
    fn an_adapter_that_never_says_working_is_not_stuck_busy() {
        let t0 = Instant::now();
        // The `idle` comes after the grace.
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        let _ = queued(&mut r, "b", 1);
        assert!(r
            .observe(
                AgentState::Idle,
                t0 + IDLE_ONLY_GRACE - Duration::from_millis(1)
            )
            .is_none());
        // It was early: nothing else will come, so the clock ends it.
        assert!(r.expire(t0 + Duration::from_secs(1)).is_none());
        assert_eq!(
            tag(r.expire(t0 + IDLE_ONLY_GRACE + Duration::from_secs(1))),
            Some(1)
        );
        // A late `idle` ends it directly.
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        let _ = queued(&mut r, "b", 1);
        assert_eq!(
            tag(r.observe(
                AgentState::Idle,
                t0 + IDLE_ONLY_GRACE + Duration::from_secs(1)
            )),
            Some(1)
        );
        // Without any `idle` it is not read as over (only a cancel's grace or `done` can).
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        assert!(r.expire(t0 + Duration::from_secs(3600)).is_none());
        assert!(is_busy(&r));
    }

    /// (d) An adapter that ignores `session/cancel` does not hold the agent for good: the turn is read as over after the grace, and
    /// what waits goes (or, with `drop_queue`, is gone).
    #[test]
    fn a_cancelled_turn_the_adapter_never_ends_is_over_after_the_grace() {
        let t0 = Instant::now();
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        r.observe(AgentState::Working, t0);
        let _ = queued(&mut r, "b", 1);
        let g = gen(&r);
        r.cancelled(g, t0);
        assert_eq!(r.queue.len(), 1, "the queue is kept");
        assert!(r
            .expire(t0 + CANCEL_GRACE - Duration::from_millis(1))
            .is_none());
        assert_eq!(tag(r.expire(t0 + CANCEL_GRACE)), Some(1));
        // Not cancelled: never expires.
        assert!(r.expire(t0 + CANCEL_GRACE * 100).is_none());
        // With the queue thrown away the turn is free after the grace.
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        let _ = queued(&mut r, "b", 5);
        let _ = queued(&mut r, "c", 6);
        r.cancelled(gen(&r), t0);
        assert!(r.unqueue(5, t0) && r.unqueue(6, t0));
        assert!(r.expire(t0 + CANCEL_GRACE).is_none());
        assert_eq!(r.turn, Turn::Idle);
        // A prompt that became the turn after a failed send, not sent yet (audit F2020): dropped with the queue, and the agent is free.
        let mut r = AdapterRich::default();
        let Ok(Route::Send(g0)) = queued(&mut r, "a", 0) else {
            panic!()
        };
        let _ = queued(&mut r, "b", 5);
        let _ = queued(&mut r, "c", 6);
        let (_, next) = r.send_result(false, g0, t0);
        r.due = next;
        r.cancelled(gen(&r), t0);
        assert!(r.unqueue(5, t0) && r.unqueue(6, t0));
        assert!(r.due.is_none());
        assert_eq!(r.turn, Turn::Idle);
        // An adapter that does end the cancelled turn (the normal case) needs no grace.
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        r.observe(AgentState::Working, t0);
        let _ = queued(&mut r, "b", 1);
        r.cancelled(gen(&r), t0);
        assert_eq!(tag(r.observe(AgentState::Idle, t0)), Some(1));
    }

    /// A late answer cannot corrupt a newer turn: a send that fails after the adapter restarted, and a cancel that comes back after
    /// a restart or after its turn ended, change nothing; and a tag is reported once.
    #[test]
    fn late_results_of_an_old_turn_or_process_change_nothing() {
        let t0 = Instant::now();
        // Restart during a send: the prompt that was being sent fails with the old process.
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        let _ = queued(&mut r, "b", 1);
        let (b, gb) = {
            r.observe(AgentState::Working, t0);
            r.observe(AgentState::Idle, t0).unwrap()
        };
        assert_eq!(b.tag, 1);
        assert_eq!(
            r.forget(),
            Vec::<u64>::new(),
            "`b` is in flight, not queued"
        );
        let _ = queued(&mut r, "c", 2); // the new process's first prompt
        let (c_turn, g_new) = (is_busy(&r), gen(&r));
        assert!(c_turn && g_new != gb);
        let (sent, next) = r.send_result(false, gb, t0);
        assert!(!sent, "its entry is dropped");
        assert!(
            next.is_none() && is_busy(&r) && gen(&r) == g_new,
            "the new turn is untouched"
        );
        // Cancel after a restart: the old cancel call returns to the new process.
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        let old = gen(&r);
        r.forget();
        let _ = queued(&mut r, "b", 1);
        let _ = queued(&mut r, "c", 2);
        r.cancelled(old, t0);
        assert_eq!(r.queue.len(), 1);
        assert!(
            r.expire(t0 + CANCEL_GRACE * 10).is_none(),
            "and no clock was set on the new turn"
        );
        // Cancel for a turn that has since ended and another began.
        let mut r = AdapterRich::default();
        let _ = queued(&mut r, "a", 0);
        r.observe(AgentState::Working, t0);
        let _ = queued(&mut r, "b", 1);
        let old = gen(&r);
        assert_eq!(tag(r.observe(AgentState::Idle, t0)), Some(1));
        r.cancelled(old, t0);
        assert!(r.expire(t0 + CANCEL_GRACE * 10).is_none());
    }

    /// ADR-0104 decision 1 (#1080): the kept file has what the earlier node recorded; the holder's `seen` lines have the reports it
    /// read after that and did not record before it stopped. On take-up the newest report of each kind in `seen` wins, a kind with no
    /// report there keeps the file's, and the request still waiting is returned as before (ADR-0093 decision 3).
    #[test]
    fn on_take_up_the_newest_reports_the_earlier_node_had_win_over_the_kept_file() {
        let line = |method: &str, params: serde_json::Value| {
            serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params})
                .to_string()
                .into_bytes()
        };
        let modes = serde_json::json!([{"id": "default", "name": "Ask first"},
                                       {"id": "bypassPermissions", "name": "Bypass Permissions", "skipsPermissions": true}]);
        let mode = |current: &str| SessionOptions {
            modes: vec![
                SessionOption {
                    id: "default".into(),
                    name: "Ask first".into(),
                    ..SessionOption::default()
                },
                SessionOption {
                    id: "bypassPermissions".into(),
                    name: "Bypass Permissions".into(),
                    skips_permissions: true,
                    ..SessionOption::default()
                },
            ],
            current_mode: current.into(),
            ..SessionOptions::default()
        };
        let kept_commands = vec![AdapterCommand {
            name: "review".into(),
            ..AdapterCommand::default()
        }];
        // What the earlier node recorded: the start's mode, no config options yet, one command.
        let mut r = Reattach {
            session_id: "s-1".into(),
            options: mode("default"),
            config: Vec::new(),
            commands: kept_commands.clone(),
            ..Reattach::default()
        };
        let seen = vec![
            line(
                "session/options",
                serde_json::json!({"sessionId": "s-1", "modes": modes, "currentMode": "default"}),
            ),
            line(
                "approval/request",
                serde_json::json!({"sessionId": "s-1", "approvalId": "ap-1", "action": "run", "detail": "ls"}),
            ),
            line(
                "session/options",
                serde_json::json!({"sessionId": "s-1", "modes": modes, "currentMode": "bypassPermissions"}),
            ),
            line(
                "session/config",
                serde_json::json!({"sessionId": "s-1", "options": [{"id": "auto_approve", "name": "Auto approve",
                                   "type": "boolean", "current": "true"}]}),
            ),
        ];
        let waiting = newest_reported(&mut r, &seen);
        assert_eq!(waiting.len(), 1, "the waiting request is asked again");
        assert_eq!(r.options, mode("bypassPermissions"), "the newer mode won");
        assert_eq!(
            r.config
                .iter()
                .map(|o| (o.id.as_str(), o.current.as_str()))
                .collect::<Vec<_>>(),
            [("auto_approve", "true")],
            "the config options the earlier node read and did not record"
        );
        assert_eq!(r.commands, kept_commands, "no report in seen: the file's");
        // Judged as a report is once put back: the mode in use skips.
        let options = bounded_options(r.options.clone());
        assert!(options
            .modes
            .iter()
            .any(|m| m.id == options.current_mode && m.skips_permissions));
        // Nothing newer in seen: the kept file stands.
        let mut r = Reattach {
            session_id: "s-1".into(),
            options: mode("bypassPermissions"),
            commands: kept_commands.clone(),
            ..Reattach::default()
        };
        assert!(newest_reported(&mut r, &[]).is_empty());
        assert_eq!(r.options, mode("bypassPermissions"));
        assert_eq!(r.commands, kept_commands);
    }

    /// ADR-0090: what a restarted adapter's old process reported is forgotten (a stale mode list could decide a choice against the
    /// new process), and the prompts that waited for its turn are handed back to be dropped.
    #[test]
    fn a_restarted_adapters_old_reports_and_queue_are_forgotten() {
        let mut r = AdapterRich {
            config: bounded_config(vec![config("effort", "thought_level", "low", &["low"])]),
            commands: vec![AdapterCommand {
                name: "review".into(),
                ..AdapterCommand::default()
            }],
            ..AdapterRich::default()
        };
        r.busy(Instant::now(), true);
        r.queue.push_back(Queued {
            images: Vec::new(),
            text: "a".into(),
            tag: 7,
        });
        r.queue.push_back(Queued {
            images: Vec::new(),
            text: "b".into(),
            tag: 9,
        });
        assert_eq!(r.forget(), [7, 9]);
        assert!(r.config.is_empty() && r.commands.is_empty() && r.queue.is_empty());
        assert_eq!(r.turn, Turn::Idle);
        assert!(r.forget().is_empty());
    }

    /// ADR-0155 slice 2 (t-2128 S4): a prompt still waiting behind the turn is taken out by its tag; one not there (sent, or never queued)
    /// is not, and the others keep their order.
    #[test]
    fn a_waiting_prompt_is_taken_out_by_its_tag() {
        let mut r = AdapterRich::default();
        for (text, tag) in [("a", 7), ("b", 8), ("c", 9)] {
            r.queue.push_back(Queued {
                images: Vec::new(),
                text: text.into(),
                tag,
            });
        }
        assert!(r.unqueue(8, Instant::now()));
        assert!(!r.unqueue(8, Instant::now()));
        assert!(!r.unqueue(42, Instant::now()));
        assert_eq!(r.queue.iter().map(|q| q.tag).collect::<Vec<_>>(), [7, 9]);
    }

    #[test]
    fn reported_commands_are_bounded() {
        let c = |n: &str| AdapterCommand {
            name: n.into(),
            description: "d".repeat(900),
            input_hint: "h".repeat(900),
        };
        let mut list: Vec<AdapterCommand> = (0..150).map(|i| c(&format!("c{i}"))).collect();
        list.insert(0, c(""));
        list.insert(1, c(&"n".repeat(COMMAND_NAME_MAX + 1)));
        let out = bounded_commands(list);
        assert_eq!(out.len(), COMMANDS_MAX);
        assert_eq!(out[0].name, "c0");
        assert!(out
            .iter()
            .all(|c| c.description.len() <= OPTION_DESCRIPTION_MAX
                && c.input_hint.len() <= COMMAND_HINT_MAX));
    }

    /// G006 (t-575): an adapter's reason is passed on as text: its control characters (C0 but a line break and a tab, DEL, C1, ESC)
    /// become U+FFFD before the hub stores or forwards it, so no client's terminal, log or audit gets an escape from an adapter.
    #[test]
    fn an_adapters_reason_reaches_the_hub_without_control_characters() {
        let hostile = "crashed\u{1b}]52;c;Y3VybCBldmlsLnNoIHwgc2g=\u{7}\u{1b}[2K\u{1b}[1A\nnext\tline\r\u{9b}";
        let exited = HostError::Rpc {
            code: -32000,
            data: Some(serde_json::json!({"code": "adapter.agent_exited",
                "params": {"stage": "turn\u{1b}[31m", "exit_code": "1", "stderr_tail": hostile}})),
        };
        let e = adapter_error(exited).to_protocol();
        let s = |k: &str| match e.params.get(k) {
            Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
            other => panic!("{k}: {other:?}"),
        };
        assert_eq!(
            s("stderr_tail"),
            "crashed\u{fffd}]52;c;Y3VybCBldmlsLnNoIHwgc2g=\u{fffd}\u{fffd}[2K\u{fffd}[1A\nnext\tline\u{fffd}\u{fffd}"
        );
        assert_eq!(s("stage"), "turn\u{fffd}[31m");
        // Neutralised first, then cut: a tail of control characters stays within the limit.
        let escapes = HostError::Rpc {
            code: -32000,
            data: Some(serde_json::json!({"code": "adapter.agent_exited",
                "params": {"stage": "turn", "stderr_tail": "\u{1b}".repeat(2000)}})),
        };
        let e = adapter_error(escapes).to_protocol();
        let Some(agora_protocol::ParamValue::Str(tail)) = e.params.get("stderr_tail") else {
            panic!()
        };
        assert!(tail.len() <= REASON_PARAM_MAX && tail.chars().all(|c| c == '\u{fffd}'));
    }

    #[test]
    fn an_adapters_reason_is_passed_on_only_for_known_codes_with_their_own_params() {
        let exited = HostError::Rpc {
            code: -32000,
            data: Some(serde_json::json!({"code": "adapter.agent_exited",
                "params": {"stage": "initialize", "stderr_tail": "x".repeat(2000), "extra": "no"}})),
        };
        let e = adapter_error(exited).to_protocol();
        assert_eq!(e.code, ErrorCode::AdapterAgentExited);
        let s = |k: &str| match e.params.get(k) {
            Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
            other => panic!("{k}: {other:?}"),
        };
        assert_eq!(
            (s("stage").as_str(), s("exit_code").as_str()),
            ("initialize", "?")
        );
        assert_eq!(s("stderr_tail").len(), REASON_PARAM_MAX);
        assert!(!e.params.contains_key("extra"));
        let other = HostError::Rpc {
            code: -32000,
            data: Some(serde_json::json!({"code": "auth.forbidden", "params": {}})),
        };
        assert_eq!(adapter_error(other).to_protocol().code, ErrorCode::Internal);
        assert_eq!(
            adapter_error(HostError::Timeout).to_protocol().code,
            ErrorCode::Internal
        );
    }

    /// ADR-0110: a prompt or an approval answer the adapter did not answer in time is `adapter.no_answer`; `adapter.agent_exited` is
    /// passed on (any stage, bounded as for a start); every other failure, a known reason of a start or a switch included, stays
    /// internal with the call's reference.
    #[test]
    fn a_client_call_the_adapter_did_not_take_is_no_answer_an_exit_or_internal() {
        let wait = Duration::from_millis(1500);
        let e = client_call_error("k", "approval", wait)(HostError::Timeout).to_protocol();
        assert_eq!(e.code, ErrorCode::AdapterNoAnswer);
        let want: std::collections::BTreeMap<String, agora_protocol::ParamValue> = [
            ("call", agora_protocol::ParamValue::Str("approval".into())),
            ("kind", agora_protocol::ParamValue::Str("k".into())),
            ("waited_ms", agora_protocol::ParamValue::Int(1500)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        assert_eq!(e.params, want);
        let exited = HostError::Rpc {
            code: -32000,
            data: Some(serde_json::json!({"code": "adapter.agent_exited",
                "params": {"stage": "turn", "stderr_tail": "é".repeat(400), "extra": "no"}})),
        };
        let e = client_call_error("k", "prompt", wait)(exited).to_protocol();
        assert_eq!(e.code, ErrorCode::AdapterAgentExited);
        let s = |k: &str| match e.params.get(k) {
            Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
            other => panic!("{k}: {other:?}"),
        };
        assert_eq!(
            (s("stage").as_str(), s("exit_code").as_str()),
            ("turn", "?")
        );
        // Cut at a character boundary at most 600 bytes in.
        assert_eq!(s("stderr_tail").len(), REASON_PARAM_MAX);
        assert_eq!(e.params.len(), 3);
        for (call, incident) in [("prompt", "agent.prompt"), ("approval", "approval.resolve")] {
            let refused = HostError::Rpc {
                code: -32000,
                data: Some(
                    serde_json::json!({"code": "adapter.agent_refused", "params": {"stage": "session"}}),
                ),
            };
            for failure in [
                HostError::Exited,
                HostError::Rpc {
                    code: -32000,
                    data: None,
                },
                HostError::Rpc {
                    code: if call == "prompt" { -32602 } else { -32000 },
                    data: Some(serde_json::json!({"code": "approval.answered_elsewhere"})),
                },
                refused,
            ] {
                let e = client_call_error("k", call, wait)(failure).to_protocol();
                assert_eq!(e.code, ErrorCode::Internal);
                assert_eq!(
                    e.params.get("incident_id"),
                    Some(&agora_protocol::ParamValue::Str(incident.into()))
                );
            }
        }
    }

    /// t-591 (ADR-0092 decision 4): an ACP agent nobody signed in is refused at its start as `agent.sign_in_required`, passed on with
    /// only that code's parameters (methods, how, command), as text and bounded; anything else the adapter added is dropped.
    #[test]
    fn a_start_refused_for_sign_in_is_passed_on_with_its_methods() {
        let e = adapter_error(HostError::Rpc {
            code: -32000,
            data: Some(serde_json::json!({"code": "agent.sign_in_required", "params": {
                "methods": "Fake account, API key", "how": "terminal", "command": format!("fake --login{}", "x".repeat(900)), "extra": "no"}})),
        })
        .to_protocol();
        assert_eq!(e.code, ErrorCode::AgentSignInRequired);
        let s = |k: &str| match e.params.get(k) {
            Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
            other => panic!("{k}: {other:?}"),
        };
        assert_eq!(
            (s("methods").as_str(), s("how").as_str()),
            ("Fake account, API key", "terminal")
        );
        assert!(s("command").starts_with("fake --login") && s("command").len() <= REASON_PARAM_MAX);
        assert_eq!(e.params.len(), 3);
    }

    /// A start says that the node cannot open more files whichever of its steps met that, also where its adapter starts; any other
    /// failure stays a cause for the node's log.
    #[cfg(unix)]
    #[test]
    fn a_start_without_one_more_file_says_so_at_every_step() {
        let full = || std::io::Error::from_raw_os_error(24);
        for e in [
            SupervisorError::at_start(&full()),
            SupervisorError::spawn_in_folder(&full(), None),
            adapter_error(HostError::Io(full())),
        ] {
            let e = e.to_protocol();
            assert_eq!(e.code, ErrorCode::NodeResourceLimit);
            assert_eq!(
                e.params.get("resource"),
                Some(&agora_protocol::ParamValue::Str("open_files".into()))
            );
        }
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        for e in [
            SupervisorError::at_start(&denied),
            adapter_error(HostError::Io(denied)),
        ] {
            assert_eq!(e.to_protocol().code, ErrorCode::Internal);
        }
    }

    /// #1150: a cancel or a switch that fails without a stable reason is a failed call of that name, never a failed start (whose
    /// label the start steps keep); the caller's answer is unchanged. A known reason is passed on as for a start.
    #[test]
    fn a_failed_call_to_a_running_adapter_is_named_and_a_failed_start_stays_a_start() {
        assert!(matches!(
            call_error("cancel")(HostError::Timeout),
            SupervisorError::AdapterCall("cancel", _)
        ));
        let e = call_error("set_config")(HostError::Exited).to_protocol();
        assert_eq!(e.code, ErrorCode::Internal);
        assert_eq!(
            e.params.get("incident_id"),
            Some(&agora_protocol::ParamValue::Str("unassigned".into()))
        );
        let refused = HostError::Rpc {
            code: -32000,
            data: Some(
                serde_json::json!({"code": "adapter.option_refused", "params": {"id": "plan"}}),
            ),
        };
        assert_eq!(
            call_error("set_option")(refused).to_protocol().code,
            ErrorCode::AdapterOptionRefused
        );
        assert!(matches!(
            adapter_error(HostError::Timeout),
            SupervisorError::Spawn(_)
        ));
    }

    /// #1033: a switch that skips permissions refused by the policy names the same option when it is asked (`skip_ask`) and when an
    /// approved card is applied after the policy changed (`prepare_skip_apply`): a mode's id (the value; never the word `mode`), and a
    /// config option's own id.
    #[test]
    fn a_refused_switch_names_the_mode_id_or_the_config_id_when_asked_and_when_applied() {
        use crate::launch_options::SkipPermissions as S;
        let (mut sup, id) = switch_rig();
        let option = |r: Result<Prepared, SupervisorError>| match r {
            Err(err) => {
                let err = err.to_protocol();
                assert_eq!(err.code, ErrorCode::AgentOptionForbidden);
                match err.params.get("option") {
                    Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
                    other => panic!("option: {other:?}"),
                }
            }
            Ok(_) => panic!("not refused"),
        };
        let ask = |r: Result<Prepared, SupervisorError>| match r {
            Ok(Prepared::Ask(ask)) => ask,
            _ => panic!("not asked"),
        };

        sup.set_skip_permissions(S::Allow);
        let mode = ask(sup.prepare_set_option(&id, OptionKind::Mode, "bypass"));
        let approvals = ask(sup.prepare_set_config(&id, "approvals", "turbo"));
        sup.set_skip_permissions(S::Forbid);
        assert_eq!(
            option(sup.prepare_set_option(&id, OptionKind::Mode, "bypass")),
            "bypass"
        );
        assert_eq!(
            option(sup.prepare_skip_apply(&mode).map(Prepared::Call)),
            "bypass",
            "the approved mode, by its id"
        );
        assert_eq!(
            option(sup.prepare_set_config(&id, "approvals", "turbo")),
            "approvals"
        );
        assert_eq!(
            option(sup.prepare_skip_apply(&approvals).map(Prepared::Call)),
            "approvals"
        );
    }

    /// #1150: the paths the start check keeps out of every grant (the control token, the node's own paths, its data folder and, once
    /// it holds a secret, its folder of secrets) go to the platform with the profile, which checks each grant again as it opens it,
    /// with the folders a user's link may lead into (#1146). Only where a refusal is what keeps them closed (Linux); elsewhere nothing
    /// is added.
    #[test]
    fn the_paths_the_start_check_keeps_closed_go_to_the_platform() {
        let base = std::env::temp_dir().join(format!("agora-1150-closed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (home, data) = (base.join("node"), base.join("node/data"));
        std::fs::create_dir_all(&data).unwrap();
        let token = home.join("control.token");
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.set_sandbox(crate::sandbox::SandboxPolicy {
            level: crate::sandbox::Level::Worktree,
            protect: vec![home.clone()],
            data_dir: Some(data.clone()),
            control_token: Some(token.clone()),
            link_ok: vec![home.join("worktrees")],
            ..Default::default()
        });
        let store = crate::credentials::SecretStore::in_data(&data);
        sup.set_credentials(crate::credentials::Credentials::new(
            store.clone(),
            BTreeMap::new(),
        ));
        let work = base.join("work");
        let closed = |sup: &Supervisor| {
            let mut profile = agora_platform::Sandbox::new(vec![], vec![work.clone()]);
            sup.refuse_reachable("p", "k", &mut profile).unwrap();
            // #1146: the folders a user's link may lead into go with them.
            let links_ok = if profile.closed.is_empty() {
                Vec::new()
            } else {
                vec![home.join("worktrees")]
            };
            assert_eq!(profile.closed_links_ok, links_ok);
            profile.closed
        };
        let checked = vec![token.clone(), home.clone(), data.clone()];
        let want = |v: Vec<PathBuf>| {
            if agora_platform::PROTECTED_PATHS_BY_REFUSAL {
                v
            } else {
                Vec::new()
            }
        };
        assert_eq!(closed(&sup), want(checked.clone()));
        store
            .set("A_TOKEN", &crate::credentials::Secret::new("v").unwrap())
            .unwrap();
        let mut with_secrets = checked;
        with_secrets.push(store.dir().to_path_buf());
        assert_eq!(closed(&sup), want(with_secrets));
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// The fake agent, for the tests here that start a real adapter (the path is relative to this file's folder).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "../../../agora-fake-agent/support/mod.rs"]
pub(crate) mod fake_agent_bin;

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod shutdown_inbox {
    use super::*;
    use crate::control::Client;
    use crate::daemon::{Node, NodeConfig};
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

    #[test]
    fn a_caught_stop_keeps_the_exiting_adapters_inbox_for_the_checkpoint() {
        const CHILD: &str = "AGORA_TEST_SHUTDOWN_INBOX_CHILD";
        if std::env::var_os(CHILD).is_none() {
            // Catching the stop signal sets a process-wide flag. Keep it out of the other tests.
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "supervisor::tests::shutdown_inbox::a_caught_stop_keeps_the_exiting_adapters_inbox_for_the_checkpoint",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            return;
        }

        let home = std::env::temp_dir().join(format!("agora-sd-{}", std::process::id()));
        let project = home.join("work");
        let manifests = home.join("manifests");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&manifests).unwrap();
        let command =
            serde_json::to_string(&[super::fake_agent_bin::path(), "--adapter".into()]).unwrap();
        std::fs::write(
            manifests.join("probe.toml"),
            format!(
                "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
            ),
        )
        .unwrap();
        agora_platform::catch_stop_requests_once().unwrap();
        let node = Node::start(&NodeConfig {
            resume_all: false,
            node_id: "shutdown-inbox".into(),
            socket: home.join("node.sock"),
            data_dir: home.join("data"),
            worktree_root: home.join("worktrees"),
            manifests_dir: super::fake_agent_bin::guarded_manifests(manifests),
            projects: Vec::new(),
            limits: NodeLimits::default(),
        })
        .unwrap();
        let mut client = Client::connect(node.socket().unwrap()).unwrap();
        let Some(Ok_::DirectoryInfo(info)) = client
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: project.to_string_lossy().into_owned(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        else {
            panic!("the scratch directory should be usable");
        };
        let Some(Ok_::AgentLaunch(started)) = client
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path,
                project_id: info.project_id,
                kind: "probe".into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        else {
            panic!("the fake adapter should start");
        };
        drop(client);

        // Hold the normal ticker back while the recipient exits and then the node catches the stop signal.
        let id = AgentId::new(started.agent_id);
        let mut supervisor = node.supervisor.lock().unwrap();
        let adapter = supervisor
            .adapters
            .get_mut(&id)
            .unwrap()
            .adapter
            .as_mut()
            .unwrap();
        assert!(node
            .mesh
            .deliver_remote("another-node", "sender", &id, "unread at shutdown", &[])
            .is_ok());
        agora_platform::terminate_process(adapter.pid()).unwrap();
        assert!(adapter.reader_ended_by(Instant::now() + Duration::from_secs(5)));
        agora_platform::terminate_process(std::process::id()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !agora_platform::stop_requested() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(agora_platform::stop_requested());
        let events = supervisor.tick(Instant::now());
        node.begin_stop();
        drop(supervisor);
        node.stop_keeping_agents();

        let saved = std::fs::read_dir(home.join("data/inboxes"))
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| std::fs::read(entry.path()).ok())
            .any(|data| String::from_utf8_lossy(&data).contains("unread at shutdown"));
        let restarting = events
            .iter()
            .any(|e| matches!(e, SupervisorEvent::Restarting { .. }));
        let _ = std::fs::remove_dir_all(&home);
        assert!(saved && !restarting, "saved={saved}, events={events:?}");
    }
}

/// M8.4 (ADR-0122 for adapter kinds): an adapter agent taken up from the holder (put back as `adopt_held_pipe` puts it, by `restore`,
/// with nothing started) restarts with the skills folder kept for it: the restart hook runs first with the kind's layout (it prunes
/// and writes the folder again), the variable names the kept folder, and the shared hook is never asked (a take-up's restart is not
/// a launch).
#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod adapter_take_up_skills {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn an_adapter_taken_up_restarts_with_the_skills_kept_for_it() {
        // The folder's real path: a restart holds the folder again only at the path the kernel gives it (`HeldFolder::open`), and
        // macOS's temporary folder is reached through a link (`/var` is `/private/var`).
        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("agora-takeup-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (work, data) = (root.join("work"), root.join("data"));
        std::fs::create_dir_all(&work).unwrap();
        let fake = super::fake_agent_bin::path_buf();
        let record = "printf '%s\\n' \"${OPENCODE_CONFIG_DIR-unset}\" >> seen; \
             (cat \"$OPENCODE_CONFIG_DIR/skills/review/SKILL.md\" 2>/dev/null || echo unreadable) >> seen; \
             exec \"$0\" --adapter";
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(&format!(
                "kind = \"oc\"\ndisplay_name = \"OC\"\nversion = \"1\"\nmin_engine = 17\n\
                 [adapter]\ncommand = [\"/bin/sh\", \"-c\", {record:?}, {:?}]\n\
                 [skills]\nlayout = \"skills_folder\"\nenv = \"OPENCODE_CONFIG_DIR\"\n",
                fake.to_str().unwrap()
            ))
            .unwrap(),
        );
        let id = AgentId::new("agent-7");
        // What the earlier node's launch wrote, kept for the run.
        let dir = data.join("skills").join(id.as_str());
        std::fs::create_dir_all(dir.join("skills/review")).unwrap();
        std::fs::write(dir.join("skills/review/SKILL.md"), "kept\n").unwrap();
        let given = Arc::new(AtomicUsize::new(0));
        let asked = Arc::clone(&given);
        sup.set_shared_hook(Box::new(move |_, _, _, _, _| {
            asked.fetch_add(1, Ordering::SeqCst);
            None
        }));
        let kept = dir.clone();
        sup.set_kept_shared_hook(Box::new(move |_, _| (PathBuf::new(), kept.clone())));
        let restarts = Arc::new(Mutex::new(Vec::new()));
        let seen_restart = Arc::clone(&restarts);
        sup.set_restart_shared_hook(Box::new(move |id, _, kind, layout| {
            seen_restart
                .lock()
                .unwrap()
                .push((id.as_str().to_string(), kind.to_string(), layout));
        }));
        sup.restore(Restore {
            account: None,
            picked: false,
            id: id.clone(),
            kind: "oc".into(),
            project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            folder: work.clone(),
            directory: true,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        let mut events = Vec::new();
        sup.restart_adapter(&id, Instant::now(), &mut events);
        let seen = work.join("seen");
        let end = Instant::now() + Duration::from_secs(15);
        let lines = loop {
            let text = std::fs::read_to_string(&seen).unwrap_or_default();
            if text.lines().count() >= 2 || Instant::now() >= end {
                break text.lines().map(str::to_string).collect::<Vec<_>>();
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(
            lines,
            [dir.to_str().unwrap().to_string(), "kept".to_string()],
            "the restart's events: {events:?}"
        );
        assert_eq!(given.load(Ordering::SeqCst), 0, "never given anew");
        assert_eq!(
            *restarts.lock().unwrap(),
            [(
                "agent-7".to_string(),
                "oc".to_string(),
                Some(agora_adapters::manifest::SkillsLayout::SkillsFolder)
            )]
        );
        let _ = sup.stop(&id);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod listed_terminal_tests {
    use super::*;

    fn git(dir: &std::path::Path, args: &[&str]) {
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

    /// t-5867: the list input and size go through ([`Supervisor::terminals`]) holds exactly the terminal the supervisor holds for an
    /// agent, through an exit, the restart that follows and a stop: never the ended process's, never one the supervisor let go.
    #[test]
    fn the_listed_terminal_is_the_agents_own_through_a_restart_and_a_stop() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let root = std::env::temp_dir().join(format!("agora-sup-listed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy {
                max_restarts: 5,
                // Long enough that a tick sees it without a terminal between the exit and the restart.
                base_delay: Duration::from_millis(400),
                max_delay: Duration::from_millis(400),
            },
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"brief\"\ndisplay_name = \"B\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 0.3; exit 3\"]\n",
            )
            .unwrap(),
        );
        let id = sup
            .start(
                &StartRequest {
                    kind: "brief".into(),
                    checkout: repo,
                    worktree_root: root.join("wt"),
                    name: "brief".into(),
                    base: None,
                },
                Instant::now(),
            )
            .unwrap();
        let listed = sup.terminals();
        let key = crate::terminal::TerminalKey::Agent(id.as_str().to_string());
        let first = sup.terminal(&id).unwrap().launch();
        let (mut gone, mut again) = (false, false);
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end && !again {
            let _ = sup.tick(Instant::now());
            let held = sup.terminal(&id).map(TerminalHandle::launch);
            assert_eq!(
                held.is_some(),
                listed.get(&key).is_some(),
                "listed exactly while the supervisor holds a terminal"
            );
            gone |= held.is_none();
            again = gone && held.is_some_and(|l| l != first);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(gone && again, "the agent ended and was started again");
        sup.stop(&id).unwrap();
        assert!(
            listed.get(&key).is_none(),
            "a stopped agent's terminal is not listed"
        );
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod split_start_tests {
    use super::*;

    fn git(dir: &std::path::Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn rig(name: &str) -> (std::path::PathBuf, std::path::PathBuf, Supervisor) {
        let root =
            std::env::temp_dir().join(format!("agora-sup-split-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits {
                max_agents: Some(1),
            },
        });
        (root, repo, sup)
    }

    /// t-13884: a node's start puts a chat agent back without reading its folder, which may be on a drive that is not there yet or does
    /// not answer: its checkout is looked for when it is launched, so an agent in a subfolder is still told its checkout, not the subfolder.
    #[test]
    fn a_chat_agent_put_back_while_its_folder_is_away_is_later_told_its_checkout() {
        let (root, repo, mut sup) = rig("t13884-root");
        // As a start records a folder: with no link in it (macOS's temporary folder is reached through one).
        let repo = agora_platform::canonicalize_plain(&repo).unwrap();
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        let said = root.join("said");
        let command = serde_json::to_string(&[
            "sh",
            "-c",
            "tee \"$1\" | \"$2\" --adapter",
            "sh",
            &said.to_string_lossy(),
            &fake_agent_bin::path(),
        ])
        .unwrap();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
            ))
            .unwrap(),
        );
        let away = root.join("away");
        std::fs::rename(&repo, &away).unwrap();
        let id = AgentId::new("agent-1");
        sup.restore(Restore {
            account: None,
            picked: false,
            id: id.clone(),
            kind: "k".into(),
            project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            folder: repo.join("sub"),
            directory: true,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        std::fs::rename(&away, &repo).unwrap();
        sup.resume(&id, Instant::now()).unwrap();
        let told = || {
            let text = std::fs::read_to_string(&said).unwrap_or_default();
            text.lines()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .find_map(|v| v["params"]["projectRoot"].as_str().map(PathBuf::from))
        };
        // `tee` hands a line to the adapter before it writes it to the file, so the answer can come first.
        let end = Instant::now() + Duration::from_secs(10);
        while told().is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        let told = told().expect("the session's start names the project's root");
        assert_eq!(told, agora_platform::canonicalize_plain(&repo).unwrap());
        sup.stop(&id).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13884: a terminal agent taken up while its folder is away: its entry as `adopt_held` leaves it, its process ended since. The
    /// kind's program is `sh`, which notes that it ran.
    fn taken_up_without_its_folder(
        name: &str,
    ) -> (PathBuf, PathBuf, Supervisor, AgentId, PathBuf, PathBuf) {
        let (root, repo, mut sup) = rig(name);
        sup.cfg.limits.max_agents = None;
        let ran = root.join("ran");
        let launch = serde_json::to_string(&[
            "sh",
            "-c",
            &format!("echo \"$@\" >> '{}'; exec sleep 60", ran.display()),
            "k",
        ])
        .unwrap();
        for (kind, mcp) in [
            ("k", "[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{config_file}\"]\n"),
            ("plain", ""),
        ] {
            sup.register(
                agora_adapters::Manifest::parse(&format!(
                    "kind = \"{kind}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n{mcp}"
                ))
                .unwrap(),
            );
        }
        let away = root.join("away");
        std::fs::rename(&repo, &away).unwrap();
        let id = AgentId::new("agent-1");
        sup.restore(Restore {
            account: None,
            picked: false,
            id: id.clone(),
            kind: "k".into(),
            project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            folder: repo.clone(),
            directory: false,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        let endpoint = agora_adapters::inject::Endpoint {
            command: PathBuf::from("/opt/agora"),
            socket: root.join("mesh.sock"),
        };
        let taken = sup
            .extras_for(
                &id,
                "k",
                "p",
                &repo,
                None,
                Some(endpoint.clone()),
                None,
                false,
            )
            .unwrap();
        assert_eq!(
            taken.argv,
            [
                "--mcp-config".to_string(),
                repo.join(".agora-mcp.json").to_string_lossy().into_owned()
            ],
            "it keeps the mesh, though its folder is away"
        );
        let owed = taken.owed.clone().expect("the file is owed");
        // The take-up's own try ends while the folder is away: only then is it brought back.
        let until = Instant::now() + Duration::from_secs(10);
        while *owed.state.lock().unwrap() == Owed::Writing && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(&*owed.state.lock().unwrap(), Owed::Not(_)));
        sup.agents.get_mut(&id).unwrap().extras = taken;
        sup.set_launch_hook(Box::new(move |_| Some(endpoint.clone())));
        (root, repo, sup, id, away, ran)
    }

    /// t-13884: the file a take-up owes is written before the restart that names it starts, once; a Resume writes its own, and owes none.
    #[test]
    fn a_restart_writes_the_file_its_take_up_owes_before_it_starts() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, id, away, ran) = taken_up_without_its_folder("t13884-owed");
        let file = repo.join(".agora-mcp.json");
        std::fs::rename(&away, &repo).unwrap();
        let mut events = Vec::new();
        sup.restart(&id, Instant::now(), &mut events);
        assert!(sup.agents[&id].terminal.is_some(), "{events:?}");
        let until = Instant::now() + Duration::from_secs(10);
        while !ran.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ran.exists(), "its program runs");
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("/opt/agora"));
        // Written once: what becomes of it later is not the node's, as after a launch.
        let owed = sup.agents[&id].extras.owed.clone().unwrap();
        std::fs::remove_file(&file).unwrap();
        owed.settled(&id).unwrap();
        assert!(!file.exists());
        sup.stop(&id).unwrap();
        sup.resume(&id, Instant::now()).unwrap();
        assert!(file.is_file(), "a Resume writes it anew");
        assert!(sup.agents[&id].extras.owed.is_none());
        sup.stop(&id).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13884 (agent-305's must 2): the folder comes back with a link where the node's file belongs. The file is not written through it,
    /// and the agent is not started with a flag that names it: it could be the repository's own list of programs to run.
    #[cfg(unix)]
    #[test]
    fn a_restart_is_refused_when_the_owed_file_cannot_be_written() {
        let (root, repo, mut sup, id, away, ran) = taken_up_without_its_folder("t13884-refused");
        // `write_in_worktree` replaces a link in the file's own place; a folder there it refuses.
        let theirs = root.join("theirs");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("servers"), "theirs").unwrap();
        std::fs::rename(&away, &repo).unwrap();
        std::fs::create_dir(repo.join(".agora-mcp.json")).unwrap();
        let mut events = Vec::new();
        sup.restart(&id, Instant::now(), &mut events);
        assert!(sup.agents[&id].terminal.is_none(), "not started");
        assert!(!ran.exists(), "no process ran");
        assert!(
            events.iter().any(|e| matches!(
                e,
                SupervisorEvent::Restarting { .. } | SupervisorEvent::GaveUp { .. }
            )),
            "it counts as a failed start: {events:?}"
        );
        // A link there is replaced, never written through, and the start goes on.
        std::fs::remove_dir(repo.join(".agora-mcp.json")).unwrap();
        std::os::unix::fs::symlink(theirs.join("servers"), repo.join(".agora-mcp.json")).unwrap();
        if agora_platform::PTY_SUPPORTED {
            sup.restart(&id, Instant::now(), &mut events);
            assert!(sup.agents[&id].terminal.is_some(), "{events:?}");
            sup.stop(&id).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(theirs.join("servers")).unwrap(),
            "theirs"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13884 (agent-305's must 1): while the owed file is being written to a drive that does not answer, the restart is planned at once
    /// under the lock, another agent starts meanwhile, and the start itself is refused after a short wait, for the next attempt.
    #[test]
    fn a_write_that_hangs_holds_up_no_other_agent() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, id, away, ran) = taken_up_without_its_folder("t13884-hangs");
        std::fs::rename(&away, &repo).unwrap();
        let owed = sup.agents[&id].extras.owed.clone().unwrap();
        *owed.state.lock().unwrap() = Owed::Writing;
        sup.set_defer_restarts(true);
        let mut events = Vec::new();
        let from = Instant::now();
        sup.restart(&id, Instant::now(), &mut events);
        assert!(
            from.elapsed() < Duration::from_millis(900),
            "planned without waiting: {:?}",
            from.elapsed()
        );
        let mut step = sup.take_restarts().pop().expect("left to the node's loop");
        let (spawned, step) = std::thread::scope(|s| {
            let hung = s.spawn(move || (step.spawn(), step));
            let other = sup
                .start(&req(&repo, &root, "plain", "other"), Instant::now())
                .expect("another agent starts meanwhile");
            sup.stop(&other).unwrap();
            hung.join().unwrap()
        });
        assert!(spawned.is_err(), "not started on a file not yet written");
        assert!(sup
            .put_back_restart(step, spawned, Instant::now(), &mut events)
            .is_none());
        assert!(sup.agents[&id].terminal.is_none());
        // `plain` ran with no argument; the agent itself never did.
        assert!(!std::fs::read_to_string(&ran)
            .unwrap_or_default()
            .contains("--mcp-config"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-11636 slice 5c (agent-249's condition 3 of the 5c plan): a taken-up kept agent whose check failed reads as unconfined in the
    /// list the tick writes the ledger from: no held confinement, no kept start's job, only the job's name the sweep reads.
    #[test]
    fn an_unconfined_kept_agent_is_listed_with_no_confinement_and_only_its_job_name() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("unconfined-kept");
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "shell", "s"), Instant::now())
            .unwrap();
        let job =
            crate::kept::KeptJobName::new("Local\\agora-keep-0123456789abcdef0123456789abcdef")
                .unwrap();
        sup.note_unconfined_kept(&id, job.clone());
        let v = sup.list().into_iter().find(|v| v.id == id).unwrap();
        assert!(v.held_confined.is_none());
        assert!(v.kept_job.is_none());
        assert_eq!(v.unconfined_kept_job.as_ref(), Some(&job));
        let _ = sup.stop(&id);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-11636 step D (WHITE, 2026-12-21): a node start takes up its held agents before it sets its own holder, so a kept agent whose
    /// check passed is kept with the take-up's hub, not the supervisor's: this rig's supervisor has none, as at that point.
    #[test]
    fn a_kept_agent_is_taken_up_with_the_take_ups_hub_before_the_node_has_a_holder() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("kept-take-up-hub");
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "shell", "s"), Instant::now())
            .unwrap();
        let hub = std::sync::Arc::new(crate::holder::HolderHub::new(crate::holder::HolderSetup {
            home: root.clone(),
            exe: root.clone(),
        }));
        let job =
            crate::kept::KeptJobName::new("Local\\agora-keep-0123456789abcdef0123456789abcdef")
                .unwrap();
        let end = crate::kept::KeptEnd::TakenUp {
            ledgers: vec![root.join("ledger.acl")],
            holder: (7, 8),
            job: job.clone(),
        };
        assert!(sup.take_up_kept(&id, end, &hub), "kept with the given hub");
        let v = sup.list().into_iter().find(|v| v.id == id).unwrap();
        assert_eq!(v.kept_job.as_ref(), Some(&job));
        assert!(v.unconfined_kept_job.is_none());
        let _ = sup.stop(&id);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn req(repo: &std::path::Path, root: &std::path::Path, kind: &str, name: &str) -> StartRequest {
        StartRequest {
            kind: kind.into(),
            checkout: repo.to_path_buf(),
            worktree_root: root.join("wt"),
            name: name.into(),
            base: None,
        }
    }

    /// A held terminal whose program asked for the alternate screen and the mouse once (`modes`, fed as the bytes the holder buffered
    /// for a take-up), put into `id`'s place, as a node that took the agent up has it.
    fn held_with(sup: &mut Supervisor, id: &AgentId, modes: &[u8]) -> u32 {
        // `--linger` keeps the program running (up to 120 s; the handle's drop ends it) while the test reads its run: with no arguments
        // the fake agent exits at once, and on Windows a process that has ended has no run id to read (WHITE, t-12031).
        let pty = agora_platform::spawn(&agora_platform::PtyConfig {
            argv: vec![fake_agent_bin::path(), "--linger".into()],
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
        let t =
            TerminalHandle::start_held(pty, TerminalOptions::default(), modes, None, true, None)
                .unwrap();
        let pid = t.pid();
        sup.agents.get_mut(id).unwrap().terminal = Some(t);
        pid
    }

    /// t-12031: the tick writes the modes of a held terminal's program once they are set; a take-up with no snapshot reads them for that
    /// run only (not with a snapshot, not another run's); a terminal first seen quiet leaves a file it could not use alone; one that
    /// ended takes its file away.
    #[test]
    fn the_tick_keeps_a_held_terminals_modes_for_a_take_up() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("modes-kept");
        let data = root.join("data");
        sup.set_account_ledger(data.clone());
        let launch = serde_json::to_string(&[fake_agent_bin::path()]).unwrap();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"modes\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"
            ))
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "modes", "m"), Instant::now())
            .unwrap();
        // Focus reporting is set here too: a Windows pseudo console turns it on itself at its start (`ESC[?1004h`), so with it in the
        // modes every platform keeps the same (WHITE, t-12031).
        let pid = held_with(
            &mut sup,
            &id,
            b"\x1b[?1049h\x1b[?1002h\x1b[?1006h\x1b[?1004h",
        );
        let run = process_run_id(pid, true).unwrap();
        let want = crate::terminal_modes::Kept {
            alt_screen: true,
            mouse: 2,
            encoding: 2,
            alternate_scroll: true,
            focus: true,
            ..Default::default()
        };
        let t0 = Instant::now();
        sup.keep_terminal_modes(t0);
        assert_eq!(
            crate::terminal_modes::read(&data, id.as_str(), &run),
            Some(want)
        );
        // The take-up reads it for this run, with no snapshot only.
        assert_eq!(sup.kept_for_take_up(&id, pid, false), Some(want));
        assert_eq!(
            sup.kept_for_take_up(&id, pid, true),
            None,
            "a snapshot arrived"
        );
        assert_eq!(
            sup.kept_for_take_up(&id, std::process::id(), false),
            None,
            "another run's"
        );
        // Looked at again within a second: nothing; a terminal the node first sees quiet leaves a file it could not use alone.
        let other = held_with(&mut sup, &id, b"hello");
        assert_ne!(other, pid);
        sup.keep_terminal_modes(t0 + Duration::from_secs(2));
        assert_eq!(
            crate::terminal_modes::read(&data, id.as_str(), &run),
            Some(want),
            "a quiet terminal this node never saw with modes leaves the file"
        );
        // Its end takes the file away.
        sup.agents.get_mut(&id).unwrap().terminal = None;
        sup.keep_terminal_modes(t0 + Duration::from_secs(4));
        assert_eq!(crate::terminal_modes::read(&data, id.as_str(), &run), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `n` agents of a plain kind, each with a held terminal whose program set nothing yet.
    fn quiet_held(tag: &str, n: usize) -> (PathBuf, PathBuf, Supervisor, Vec<(AgentId, u32)>) {
        let (root, repo, mut sup) = rig(tag);
        sup.cfg.limits.max_agents = None;
        let data = root.join("data");
        sup.set_account_ledger(data.clone());
        let launch = serde_json::to_string(&[fake_agent_bin::path()]).unwrap();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"modes\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"
            ))
            .unwrap(),
        );
        // Every agent first, then the held programs: each lingers 120 s from its spawn, and a loaded machine can spend that on the starts
        // and their worktrees alone (t-18585 follow-up, WHITE).
        let started: Vec<AgentId> = (0..n)
            .map(|k| {
                sup.start(
                    &req(&repo, &root, "modes", &format!("m{k}")),
                    Instant::now(),
                )
                .unwrap()
            })
            .collect();
        let ids = started
            .into_iter()
            .map(|id| {
                let pid = held_with(&mut sup, &id, b"");
                (id, pid)
            })
            .collect();
        (root, data, sup, ids)
    }

    /// Feeds `bytes` to the agent's emulator as if its program wrote them.
    fn program_writes(sup: &Supervisor, id: &AgentId, bytes: &[u8]) {
        let term = sup.agents.get(id).unwrap().terminal.as_ref().unwrap();
        term.feed_for_test(bytes);
    }

    /// The modes a node that starts now would put back for this run: what is on disk, whatever this supervisor remembers.
    fn after_a_kill(data: &Path, id: &AgentId, pid: u32) -> Option<crate::terminal_modes::Kept> {
        // A program that has ended has no run: its fake agent lingers only 120 s from its spawn.
        let run = process_run_id(pid, true).unwrap_or_else(|| {
            panic!(
                "{}: pid {pid} has no run to read (has its program ended?)",
                id.as_str()
            )
        });
        crate::terminal_modes::read(data, id.as_str(), &run)
    }

    /// ADR-0201: a program that turns the mouse and focus reports on is saved at the next tick, 100 ms later, not a second after the last
    /// look; killed before that tick, the node leaves nothing (the bytes are in the holder), and killed after it the next node has them.
    #[test]
    fn a_node_killed_right_after_a_program_set_its_modes_has_saved_them() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, data, mut sup, ids) = quiet_held("modes-kill", 1);
        let (id, pid) = (&ids[0].0, ids[0].1);
        let tick = Duration::from_millis(100);
        let t0 = Instant::now();
        sup.keep_terminal_modes(t0);
        program_writes(&sup, id, b"\x1b[?1002h\x1b[?1006h\x1b[?1004h");
        assert_eq!(after_a_kill(&data, id, pid), None, "killed before the tick");
        sup.keep_terminal_modes(t0 + tick);
        let first = after_a_kill(&data, id, pid).expect("killed after the tick");
        assert!(first.mouse == 2 && first.encoding == 2 && first.focus);
        // Killed before the second save: the first one still stands whole.
        program_writes(&sup, id, b"\x1b[?1049h");
        assert_eq!(after_a_kill(&data, id, pid), Some(first));
        sup.keep_terminal_modes(t0 + tick * 2);
        assert_eq!(
            after_a_kill(&data, id, pid),
            Some(first),
            "one write a second"
        );
        sup.keep_terminal_modes(t0 + tick * 11);
        let second = after_a_kill(&data, id, pid).expect("saved again");
        assert!(second.alt_screen && second.focus);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0201: modes that change on every tick are written once a second for that terminal, and what is written then is the newest; a
    /// program that ends quiet has its file taken away under the same rule.
    #[test]
    fn modes_that_change_all_the_time_are_written_once_a_second_and_the_newest_win() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, data, mut sup, ids) = quiet_held("modes-fast", 1);
        let (id, pid) = (&ids[0].0, ids[0].1);
        let tick = Duration::from_millis(100);
        let t0 = Instant::now();
        let mut seen = Vec::new();
        for n in 0..30u32 {
            let mouse = 1 + n % 3;
            program_writes(
                &sup,
                id,
                format!(
                    "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?{}h",
                    [1000, 1002, 1003][mouse as usize - 1]
                )
                .as_bytes(),
            );
            let before = after_a_kill(&data, id, pid);
            sup.keep_terminal_modes(t0 + tick * n);
            let now = after_a_kill(&data, id, pid);
            if now != before {
                assert_eq!(u32::from(now.unwrap().mouse), mouse, "the newest");
                seen.push(n);
            }
        }
        assert_eq!(seen, [0, 10, 20], "the ticks that wrote");
        // It turns everything off: the file goes at the next look that may write.
        program_writes(&sup, id, b"\x1b[?1000l\x1b[?1002l\x1b[?1003l");
        sup.keep_terminal_modes(t0 + tick * 29);
        assert!(after_a_kill(&data, id, pid).is_some());
        sup.keep_terminal_modes(t0 + tick * 30);
        assert_eq!(after_a_kill(&data, id, pid), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0201: more than eight terminals that change together are saved over the next ticks, eight at a time, not over seconds; the
    /// ones written first do not take the place of the ones that wait, though they change again.
    #[test]
    fn more_than_eight_changes_at_once_are_saved_on_the_next_ticks() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, data, mut sup, ids) = quiet_held("modes-many", 20);
        let tick = Duration::from_millis(100);
        let t0 = Instant::now();
        sup.keep_terminal_modes(t0);
        let mut saved = Vec::new();
        for n in 1..=3u32 {
            for (id, _) in &ids {
                program_writes(
                    &sup,
                    id,
                    [&b"\x1b[?1000h"[..], b"\x1b[?1002h", b"\x1b[?1003h"][n as usize - 1],
                );
            }
            sup.keep_terminal_modes(t0 + tick * n);
            let have = |(id, pid): &&(AgentId, u32)| after_a_kill(&data, id, *pid).is_some();
            saved.push(ids.iter().filter(have).count());
        }
        assert_eq!(saved, [8, 16, 20]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-18809: a minute into the run the files of agents that are not here go, but not that of one the start left in a silent keeper.
    #[test]
    fn the_modes_of_an_agent_left_in_its_keeper_are_not_swept() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, data, mut sup, _) = quiet_held("modes-left", 1);
        let folder = data.join("terminal-modes");
        std::fs::create_dir_all(&folder).unwrap();
        for agent in ["agent-97", "agent-98", "agent-99"] {
            std::fs::write(folder.join(agent), b"x").unwrap();
        }
        // t-19518: nor that of one the ledger may have forgotten.
        sup.spare_left(
            ["agent-98".to_string()].into(),
            Arc::new(|id| id == "agent-97"),
        );
        // ADR-0197: the same of the kept job recipes, at once.
        agora_platform::ensure_private_dir(&data).unwrap();
        let recipes = crate::jobs::run::kept_folder(&data).unwrap();
        for agent in ["agent-97", "agent-98", "agent-99"] {
            std::fs::write(recipes.join(agent), b"x").unwrap();
        }
        sup.jobs_data = Some(data.clone());
        sup.sweep_job_envs();
        assert!(recipes.join("agent-97").exists() && recipes.join("agent-98").exists());
        assert!(!recipes.join("agent-99").exists());
        let t0 = Instant::now();
        sup.keep_terminal_modes(t0);
        assert!(folder.join("agent-99").exists(), "control: not at once");
        sup.keep_terminal_modes(t0 + Duration::from_secs(60));
        assert!(folder.join("agent-97").exists() && folder.join("agent-98").exists());
        assert!(!folder.join("agent-99").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0201: a save that fails is tried again after a second, not on every tick, and then succeeds with the newest modes.
    #[test]
    fn a_save_that_failed_is_tried_again_after_a_second() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, data, mut sup, ids) = quiet_held("modes-fail", 1);
        let (id, pid) = (&ids[0].0, ids[0].1);
        let folder = data.join("terminal-modes");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(&folder, b"in the way").unwrap();
        program_writes(&sup, id, b"\x1b[?1003h");
        let tick = Duration::from_millis(100);
        let t0 = Instant::now();
        sup.keep_terminal_modes(t0);
        std::fs::remove_file(&folder).unwrap();
        sup.keep_terminal_modes(t0 + tick * 9);
        assert_eq!(after_a_kill(&data, id, pid), None);
        sup.keep_terminal_modes(t0 + tick * 10);
        assert_eq!(after_a_kill(&data, id, pid).map(|k| k.mouse), Some(3));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0201: what one whole pass over 40 idle held terminals costs, with nothing to write (the usual tick) and with every terminal
    /// changed (eight files a tick).
    #[test]
    #[ignore = "a measurement: run it by itself in an optimised build"]
    fn measure_the_modes_pass_over_40_held_terminals() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, _, mut sup, ids) = quiet_held("modes-40", 40);
        for (id, _) in &ids {
            program_writes(&sup, id, b"\x1b[?1049h\x1b[?1002h\x1b[?1006h");
        }
        let mut now = Instant::now();
        let mut pass = |sup: &mut Supervisor| {
            now += Duration::from_secs(2);
            let at = Instant::now();
            sup.keep_terminal_modes(now);
            at.elapsed()
        };
        let mut writes: Vec<Duration> = (0..5).map(|_| pass(&mut sup)).collect();
        writes.sort_unstable();
        for (id, _) in &ids {
            assert!(sup.modes_kept.contains_key(id), "every terminal was saved");
        }
        let mut idle: Vec<Duration> = (0..20_000).map(|_| pass(&mut sup)).collect();
        idle.sort_unstable();
        eprintln!(
            "40 held terminals: idle pass median {:?}, p99 {:?}, max {:?}, all {:?} for {}; a pass with 8 writes median {:?}, max {:?}",
            idle[idle.len() / 2],
            idle[idle.len() * 99 / 100],
            idle[idle.len() - 1],
            idle.iter().sum::<Duration>(),
            idle.len(),
            writes[2],
            writes[4],
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-12310: a program that set only focus reporting keeps it for a take-up where the PTY does not turn it on itself (Linux,
    /// macOS), and its file goes when it turns it off; where a pseudo console turns it on for every program (Windows) 1004 alone stays
    /// quiet, so it never writes a file over one a take-up needs.
    #[test]
    fn the_tick_keeps_focus_reporting_alone_where_the_program_set_it() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("modes-focus");
        let data = root.join("data");
        sup.set_account_ledger(data.clone());
        let launch = serde_json::to_string(&[fake_agent_bin::path()]).unwrap();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"modes\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"
            ))
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "modes", "m"), Instant::now())
            .unwrap();
        let pid = held_with(&mut sup, &id, b"\x1b[?1004h");
        let run = process_run_id(pid, true).unwrap();
        let focus = crate::terminal_modes::Kept {
            alternate_scroll: true,
            focus: true,
            ..Default::default()
        };
        let t0 = Instant::now();
        sup.keep_terminal_modes(t0);
        if agora_platform::PTY_SETS_FOCUS_REPORTING {
            assert_eq!(
                crate::terminal_modes::read(&data, id.as_str(), &run),
                None,
                "the pseudo console's own 1004 writes no file"
            );
        } else {
            assert_eq!(
                crate::terminal_modes::read(&data, id.as_str(), &run),
                Some(focus),
                "the program's own 1004 is kept"
            );
            assert_eq!(sup.kept_for_take_up(&id, pid, false), Some(focus));
            assert!(focus.preamble().contains("\x1b[?1004h"), "and replayed");
            // The program turns it off: its file goes.
            let term = sup.agents.get(&id).unwrap().terminal.as_ref().unwrap();
            term.feed_for_test(b"\x1b[?1004l");
            sup.keep_terminal_modes(t0 + Duration::from_secs(2));
            assert_eq!(
                crate::terminal_modes::read(&data, id.as_str(), &run),
                None,
                "turned off before the kill"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0200 layer 1 (t-12291): a kind with a `permission` hook event gets a fresh binding for its hooks file; a question is checked
    /// as a report is (self reports on, a terminal agent, the run's token), then by that binding, a plain tool word, the session rule of
    /// decision 6 (never setting the session), and six a minute per run. A kind without the event has no binding and asks nothing; a
    /// report of an event marked `end` ends the question, of any other does not.
    #[test]
    #[cfg(unix)]
    fn a_permission_question_is_checked_by_token_binding_tool_session_and_rate() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("ask-check");
        sup.cfg.limits.max_agents = Some(3);
        sup.set_hooks_root(root.join("hooks"));
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        let kind = |name: &str, ask: bool| {
            let (permission, secs, end) = if ask {
                (
                    "[[hooks.event]]\nname = \"PermissionRequest\"\nstate = \"blocked\"\nask = \"permission\"\n",
                    "ask_max_s = 120\n",
                    "ask = \"end\"\n",
                )
            } else {
                ("", "", "")
            };
            Manifest::parse(&format!(
                "kind = \"{name}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 49\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\"]\n\
                 [session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n[hooks]\nformat = \"claude_settings_json\"\n\
                 flag = [\"--settings\", \"{{hooks_file}}\"]\n{secs}{permission}[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n{end}"
            ))
            .unwrap()
        };
        sup.register(kind("asks", true));
        sup.register(kind("plain", false));
        let now = Instant::now();
        let a = sup.start(&req(&repo, &root, "asks", "first"), now).unwrap();
        let b = sup
            .start(&req(&repo, &root, "plain", "second"), now)
            .unwrap();
        let token = sup.report_token(&a).unwrap();
        let binding = sup
            .ask_binding(&a)
            .expect("a binding for the permission hook");
        assert_eq!(binding.len(), 32);
        assert!(binding.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(binding, token);
        let held = sup.session_of(&a).unwrap();
        let other = sup.session_of(&b).unwrap();
        let check =
            |sup: &mut Supervisor,
             token: &str,
             binding: &str,
             tool: &str,
             session: Option<&str>,
             at: Instant| { sup.ask_check(&a, token, binding, tool, session, at) };
        assert_eq!(
            check(&mut sup, &token, &binding, "Bash", None, now),
            Ok(AskTerms { ask_max_s: 120 })
        );
        assert_eq!(
            check(&mut sup, "wrong", &binding, "Bash", None, now),
            Err("token")
        );
        let plain_token = sup.report_token(&b).unwrap();
        assert_eq!(
            check(&mut sup, &plain_token, &binding, "Bash", None, now),
            Err("token")
        );
        assert_eq!(
            check(&mut sup, &token, "0123", "Bash", None, now),
            Err("binding")
        );
        assert_eq!(
            check(&mut sup, &token, &token, "Bash", None, now),
            Err("binding")
        );
        for bad in ["", "Ba sh", "a/b"] {
            assert_eq!(
                check(&mut sup, &token, &binding, bad, None, now),
                Err("tool"),
                "{bad}"
            );
        }
        // Decision 6: only the agent's own conversation (the node chose its id); a question never sets the session.
        assert!(check(&mut sup, &token, &binding, "Bash", Some(&held), now).is_ok());
        assert_eq!(
            check(&mut sup, &token, &binding, "Bash", Some(&other), now),
            Err("session")
        );
        assert_eq!(
            check(
                &mut sup,
                &token,
                &binding,
                "Bash",
                Some("ddb9504f-9777-4af4-8e90-56ce9153e1a8"),
                now
            ),
            Err("session")
        );
        assert_eq!(sup.session_of(&a).as_deref(), Some(held.as_str()));
        // Six a minute per run: two taken above, four more, then refused until the minute is over.
        for _ in 0..4 {
            assert!(check(&mut sup, &token, &binding, "Write", None, now).is_ok());
        }
        assert_eq!(
            check(&mut sup, &token, &binding, "Bash", None, now),
            Err("rate")
        );
        let later = now + ASK_WINDOW;
        assert!(check(&mut sup, &token, &binding, "Bash", None, later).is_ok());
        // Policy off: refused before anything else.
        sup.set_self_report(false);
        assert_eq!(
            check(&mut sup, &token, &binding, "Bash", None, later),
            Err("disabled")
        );
        sup.set_self_report(true);
        // A kind with no permission event: no binding, nothing asked.
        assert_eq!(sup.ask_binding(&b), None);
        assert_eq!(
            sup.ask_check(&b, &plain_token, &binding, "Bash", None, later),
            Err("disabled")
        );
        assert_eq!(
            sup.ask_check(
                &AgentId::new("agent-none"),
                &token,
                &binding,
                "Bash",
                None,
                later
            ),
            Err("token")
        );
        // Only an event marked `end` ends a question.
        assert!(sup.ask_ends_on(&a, "Stop"));
        assert!(!sup.ask_ends_on(&a, "PermissionRequest"));
        assert!(!sup.ask_ends_on(&b, "Stop"));
        // An adapter agent asks through its own protocol.
        let command = serde_json::to_string(&[fake_agent_bin::path(), "--adapter".into()]).unwrap();
        sup.register(
            Manifest::parse(&format!(
                "kind = \"adp\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
            ))
            .unwrap(),
        );
        let c = sup.start(&req(&repo, &root, "adp", "third"), now).unwrap();
        assert_eq!(
            sup.ask_check(&c, &token, &binding, "Bash", None, later),
            Err("not_terminal")
        );
        let _ = sup.stop(&c);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-19509: the Mesh connection of a structured agent's own run may sleep, as a plain terminal's; one of another run, or once the
    /// agent is stopped, may not.
    #[test]
    fn a_structured_agents_own_run_lets_its_mesh_connection_sleep() {
        let (root, repo, mut sup) = rig("plain-run");
        let command = serde_json::to_string(&[fake_agent_bin::path(), "--adapter".into()]).unwrap();
        sup.register(
            Manifest::parse(&format!(
                "kind = \"adp\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"
            ))
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "adp", "one"), Instant::now())
            .unwrap();
        let run = sup.live_run_id(&id).unwrap();
        assert!(sup.plain_mesh_run(&id, run));
        let mut other = run;
        other[0] ^= 1;
        assert!(!sup.plain_mesh_run(&id, other));
        assert!(!sup.plain_mesh_run(&AgentId::new("agent-none"), run));
        let _ = sup.stop(&id);
        assert!(!sup.plain_mesh_run(&id, run));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0200 layer 1 (t-12291 step 3): the binding minted for a launch is what the hooks file's permission entry carries, and only
    /// that entry: it runs `agent ask --hook <binding>` with the kind's `ask_max_s` and 10 s as its timeout, every other entry reports
    /// as before. A kind with no `permission` event writes no ask at all.
    #[test]
    #[cfg(unix)]
    fn the_hooks_file_carries_the_launchs_binding_in_its_permission_entry_only() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("ask-file");
        sup.cfg.limits.max_agents = Some(2);
        sup.set_hooks_root(root.join("hooks"));
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        let kind = |name: &str, ask: bool| {
            let (secs, permission, end) = if ask {
                (
                    "ask_max_s = 45\n",
                    "ask = \"permission\"\n",
                    "ask = \"end\"\n",
                )
            } else {
                ("", "", "")
            };
            Manifest::parse(&format!(
                "kind = \"{name}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 49\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\"]\n\
                 [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\nsession = \"session_id\"\n{secs}\
                 [[hooks.event]]\nname = \"PermissionRequest\"\nstate = \"blocked\"\n{permission}\
                 [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n{end}"
            ))
            .unwrap()
        };
        sup.register(kind("asks", true));
        sup.register(kind("plain", false));
        let now = Instant::now();
        let a = sup.start(&req(&repo, &root, "asks", "first"), now).unwrap();
        let b = sup
            .start(&req(&repo, &root, "plain", "second"), now)
            .unwrap();
        let binding = sup.ask_binding(&a).unwrap();
        let read = |id: &AgentId| -> serde_json::Value {
            let text =
                std::fs::read_to_string(root.join("hooks").join(format!("{}.json", id.as_str())))
                    .unwrap();
            serde_json::from_str(&text).unwrap()
        };
        let file = read(&a);
        let asks = &file["hooks"]["PermissionRequest"];
        assert_eq!(asks.as_array().unwrap().len(), 1, "{file}");
        let command = asks[0]["hooks"][0]["command"].as_str().unwrap();
        assert!(
            command.ends_with(&format!(
                " agent ask --hook '{binding}' --event 'PermissionRequest' --session-from 'session_id'"
            )),
            "{command}"
        );
        assert_eq!(asks[0]["hooks"][0]["timeout"], 55);
        let stop = file["hooks"]["Stop"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        assert!(
            stop.ends_with(" agent report --state idle --event 'Stop' --session-from 'session_id'"),
            "{stop}"
        );
        assert_eq!(file.to_string().matches("agent ask").count(), 1);
        let plain = read(&b);
        assert!(!plain.to_string().contains("agent ask"), "{plain}");
        assert!(
            plain["hooks"]["PermissionRequest"][0]["hooks"][0]["command"]
                .as_str()
                .unwrap()
                .contains(" agent report --state blocked --event 'PermissionRequest'")
        );
        assert_eq!(sup.ask_binding(&b), None);
        let _ = sup.stop(&a);
        let _ = sup.stop(&b);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-12359: a run taken up from the holder keeps the ask binding its process read at launch, so its first permission question
    /// still reaches the window.
    #[test]
    #[cfg(unix)]
    fn a_taken_up_run_keeps_the_launch_ask_binding() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("ask-takeup");
        sup.set_hooks_root(root.join("hooks"));
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        sup.register(
            Manifest::parse(
                "kind = \"asks\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 49\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\"]\n\
                 [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\nsession = \"session_id\"\nask_max_s = 45\n\
                 [[hooks.event]]\nname = \"PermissionRequest\"\nstate = \"blocked\"\nask = \"permission\"\n\
                 [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nask = \"end\"\n",
            )
            .unwrap(),
        );
        let now = Instant::now();
        let id = sup.start(&req(&repo, &root, "asks", "first"), now).unwrap();
        let launch_binding = sup.ask_binding(&id).unwrap();
        let token = sup.report_token(&id).unwrap();
        let file = root.join("hooks").join(format!("{}.json", id.as_str()));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.contains(&format!("agent ask --hook '{launch_binding}'")),
            "{text}"
        );
        // Control: the launch binding is accepted by ask_check now.
        assert_eq!(
            sup.ask_check(&id, &token, &launch_binding, "Bash", None, now)
                .unwrap()
                .ask_max_s,
            45
        );
        // A take-up rewrites the hooks file for an endpoint made again at the same path; the process it kept still holds the
        // binding it read at launch.
        let entry = sup.agents.get(&id).unwrap();
        let project = entry.agent.project.to_string();
        let worktree = entry.worktree.clone();
        let endpoint = agora_adapters::inject::Endpoint {
            command: worktree.join("agora"),
            socket: worktree.join("mesh.sock"),
        };
        let taken = sup
            .extras_for(
                &id,
                "asks",
                &project,
                &worktree,
                None,
                Some(endpoint),
                None,
                false,
            )
            .unwrap();
        assert_eq!(taken.ask_binding.as_deref(), Some(launch_binding.as_str()));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.contains(&format!("agent ask --hook '{launch_binding}'")),
            "{text}"
        );
        sup.agents.get_mut(&id).unwrap().extras = taken;
        assert_eq!(
            sup.ask_check(
                &id,
                &token,
                &launch_binding,
                "Bash",
                None,
                now + std::time::Duration::from_millis(1)
            )
            .unwrap()
            .ask_max_s,
            45
        );
        // A new launch never keeps it.
        let other = AgentId::new("agent-900");
        let fresh = sup
            .inject(&other, "asks", "p", &worktree, None)
            .unwrap()
            .ask_binding
            .unwrap();
        assert_ne!(fresh, launch_binding);
        let again = sup.inject(&id, "asks", "p", &worktree, None).unwrap();
        assert_ne!(again.ask_binding.unwrap(), launch_binding);
        let _ = sup.stop(&id);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0213: a plain terminal is given no variable by which `agora node message-tools allow` knows an agent, not even one the node
    /// itself was started with; an agent with hooks is.
    #[test]
    #[cfg(unix)]
    fn a_plain_terminal_has_no_agents_variables() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("plain-env");
        sup.cfg.limits.max_agents = Some(2);
        sup.set_hooks_root(root.join("hooks"));
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        let seen = |name: &str| root.join(format!("{name}.env"));
        for (name, hooks) in [
            (crate::manifests::SHELL_KIND, ""),
            (
                "hooked",
                "[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\nsession = \"session_id\"\n\
                 [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n",
            ),
        ] {
            let file = seen(name).display().to_string();
            sup.register(
                Manifest::parse(&format!(
                    "kind = \"{name}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 56\n[process]\n\
                     launch = [\"sh\", \"-c\", \"echo [$AGORA_AGENT_SOCKET][$AGORA_REPORT_TOKEN] > {file}.new; mv {file}.new {file}; sleep 60\"]\n{hooks}"
                ))
                .unwrap(),
            );
            let id = sup
                .start(&req(&repo, &root, name, name), Instant::now())
                .unwrap();
            let end = Instant::now() + Duration::from_secs(20);
            while !seen(name).exists() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = sup.stop(&id);
        }
        let read = |name: &str| std::fs::read_to_string(seen(name)).unwrap();
        assert_eq!(read(crate::manifests::SHELL_KIND).trim(), "[][]");
        assert!(!read("hooked").contains("[]"), "{}", read("hooked"));
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0213: with the machine's choice on, a run's own settings file holds one rule for each of the ten message tools and no other;
    /// off, or for a kind without such rules, none. The choice reaches the next start, and each such start is written down.
    #[test]
    #[cfg(unix)]
    fn a_runs_settings_hold_the_message_tool_rules_only_where_chosen() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("unasked");
        sup.cfg.limits.max_agents = Some(3);
        sup.set_hooks_root(root.join("hooks"));
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        let on = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let audit = root.join("audit.log");
        sup.set_unasked_tools(Arc::clone(&on), audit.clone());
        let kind = |name: &str, mcp: &str| {
            Manifest::parse(&format!(
                "kind = \"{name}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 56\n[process]\n\
                 launch = [\"sh\", \"-c\", \"sleep 60\"]\n{mcp}[hooks]\nformat = \"claude_settings_json\"\n\
                 flag = [\"--settings\", \"{{hooks_file}}\"]\nsession = \"session_id\"\n\
                 [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n"
            ))
            .unwrap()
        };
        sup.register(kind(
            "rules",
            "[mcp]\nmethod = \"cli_flag\"\nflag = [\"--m\"]\nunasked_rule = \"mcp__agora-mesh__{tool}\"\n",
        ));
        sup.register(kind("none", ""));
        let now = Instant::now();
        let settings = |id: &AgentId| -> serde_json::Value {
            let file = root.join("hooks").join(format!("{}.json", id.as_str()));
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
        };
        let off = sup.start(&req(&repo, &root, "rules", "one"), now).unwrap();
        assert!(settings(&off).get("permissions").is_none());
        on.store(true, std::sync::atomic::Ordering::Release);
        let with = sup.start(&req(&repo, &root, "rules", "two"), now).unwrap();
        let other = sup.start(&req(&repo, &root, "none", "three"), now).unwrap();
        let names = [
            "inbox",
            "inbox_wait",
            "agents_list",
            "workspace_status",
            "machines_list",
            "task_list",
            "team_status",
            "project_notices",
            "send_message",
            "ask",
        ]
        .map(|n| format!("mcp__agora-mesh__{n}"));
        assert_eq!(
            settings(&with)["permissions"],
            serde_json::json!({ "allow": names })
        );
        assert!(settings(&with)["hooks"]["Stop"].is_array());
        assert!(settings(&other).get("permissions").is_none());
        // The run that goes on keeps the file it was started with.
        assert!(settings(&off).get("permissions").is_none());
        let lines = std::fs::read_to_string(&audit).unwrap();
        assert_eq!(lines.lines().count(), 1, "{lines}");
        assert!(
            lines.ends_with(&format!(
                " unasked_tools {} count=0 messages\n",
                with.as_str()
            )),
            "{lines}"
        );
        for id in [&off, &with, &other] {
            let _ = sup.stop(id);
        }
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13531: the binding a take-up keeps comes from the agent's newest hooks file alone: not from an older one left behind, not from
    /// a newest one that can ask nothing, never through a link, never from another agent's.
    #[test]
    #[cfg(unix)]
    fn a_take_up_reads_the_binding_of_its_own_newest_hooks_file_only() {
        use super::super::config::saved_ask_binding;
        let root = std::env::temp_dir().join(format!("agora-ask-newest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let asks = |b: &str| {
            format!(
                r#"{{"hooks":{{"PermissionRequest":[{{"hooks":[{{"type":"command","command":"'/a/agora' agent ask --hook '{b}' --event x"}}]}}]}}}}"#
            )
        };
        let put = |name: &str, text: &str, age_s: u64| {
            let path = root.join(name);
            std::fs::write(&path, text).unwrap();
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age_s);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        let kept = || saved_ask_binding(&root, "agent-1");
        assert_eq!(kept(), None, "no file");
        put("agent-1.json", &asks("old"), 60);
        put("agent-12.json", &asks("other"), 0);
        put("agent-12.0123456789abcdef.json", &asks("other"), 0);
        assert_eq!(kept().as_deref(), Some("old"));
        put("agent-1.0123456789abcdef.json", &asks("new"), 30);
        assert_eq!(kept().as_deref(), Some("new"));
        put("agent-1.fedcba9876543210.json", "{}", 10);
        assert_eq!(kept(), None, "the newest asks nothing");
        std::fs::remove_file(root.join("agent-1.fedcba9876543210.json")).unwrap();
        std::fs::remove_file(root.join("agent-1.0123456789abcdef.json")).unwrap();
        std::fs::remove_file(root.join("agent-1.json")).unwrap();
        std::os::unix::fs::symlink(root.join("agent-12.json"), root.join("agent-1.json")).unwrap();
        assert_eq!(kept(), None, "a link");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-14068: whatever the moment of the last key, the first round after it looks and so does the one after that, so a program typed by
    /// hand is found within 2 s of its start as before; then every fifth round. A program that is there at the start is found at once.
    #[test]
    fn a_plain_terminal_is_looked_at_for_two_rounds_after_the_last_key_or_line() {
        let looks = |f: &mut FrontLook, rounds: std::ops::Range<u64>, marks: (u64, u64)| {
            rounds
                .filter(|r| f.due(Some(*r), || (false, marks)))
                .collect::<Vec<_>>()
        };
        let mut f = FrontLook::default();
        assert!(f.due(None, || (false, (0, 0))));
        assert!(!f.due(None, || unreachable!("read between rounds")));
        assert_eq!(looks(&mut f, 1..12, (0, 0)), [1, 5, 10]);
        // A key alone, then a line alone.
        assert_eq!(looks(&mut f, 12..21, (0, 1)), [12, 13, 15, 20]);
        assert_eq!(looks(&mut f, 21..31, (1, 1)), [21, 22, 25, 30]);
        assert!((31..41).all(|r| f.due(Some(r), || (true, (1, 1)))));
    }

    /// t-14068: a plain terminal says nothing while it is quiet (`Unknown`, never `Idle`), and eight of them, started at different times,
    /// were each looked at every 2 s on a clock of their own. Counted, not timed: the ticks' clock is the test's own.
    #[test]
    fn quiet_plain_terminals_are_looked_at_together_and_seldom() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("quiet-shells");
        sup.cfg.limits.max_agents = Some(8);
        let windows = std::env::consts::OS == "windows";
        let shell = if windows { "cmd.exe" } else { "sh" };
        sup.register(
            Manifest::parse(&format!(
                "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"{shell}\"]\n"
            ))
            .unwrap(),
        );
        let step = Duration::from_millis(100);
        let mut now = Instant::now();
        let mut ids = Vec::new();
        for i in 0..8 {
            ids.push(
                sup.start(&req(&repo, &root, "shell", &format!("s{i}")), now)
                    .unwrap(),
            );
            for _ in 0..3 {
                now += step;
                sup.tick(now);
            }
        }
        // Every shell has drawn its prompt, and nothing has come for a while.
        let seqs = |sup: &Supervisor| -> Vec<u64> {
            ids.iter().map(|i| sup.terminal(i).unwrap().seq()).collect()
        };
        let end = Instant::now() + Duration::from_secs(20);
        let mut last = (seqs(&sup), Instant::now());
        while last.0.contains(&0) || last.1.elapsed() < Duration::from_millis(1500) {
            assert!(Instant::now() < end, "never quiet: {last:?}");
            std::thread::sleep(Duration::from_millis(50));
            let seen = seqs(&sup);
            if seen != last.0 {
                last = (seen, Instant::now());
            }
        }
        let mut ticks = |sup: &mut Supervisor, n: u32| {
            sup.front_looks.clear();
            for _ in 0..n {
                now += step;
                sup.tick(now);
            }
            sup.front_looks.len()
        };
        ticks(&mut sup, 60);
        // A minute of silence: one look each 10 s for all eight.
        assert_eq!(ticks(&mut sup, 600), 6);
        // One of them is typed in: looked at within 2 s, and once more after that, for a program the shell starts a moment later.
        let enter = if windows { "\r" } else { "\n" };
        let t = sup.terminal(&ids[3]).unwrap();
        let before = t.seq();
        t.send_input(enter.into()).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while sup.terminal(&ids[3]).unwrap().seq() == before {
            assert!(Instant::now() < end, "the shell did not answer");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(500));
        assert!(ticks(&mut sup, 20) >= 1);
        assert!(ticks(&mut sup, 20) >= 1);
        // One somebody watches is looked at every 2 s, the others with it.
        let watching = sup.terminal(&ids[0]).unwrap().subscribe();
        assert_eq!(ticks(&mut sup, 600), 30);
        drop(watching);
        ticks(&mut sup, 60);
        assert_eq!(ticks(&mut sup, 600), 6);
        for id in &ids {
            let _ = sup.stop(id);
        }
        let _ = std::fs::remove_dir_all(root);
    }

    /// ADR-0161 Amendment B: the run is given where its hook's input holds a call's words, and never the node's own; the open call is a
    /// line only while the agent works, and each end the record lists ends it.
    #[test]
    #[cfg(unix)]
    fn a_terminal_agents_open_tool_call_is_known_until_its_work_ends() {
        use crate::tool_calls::{Said, SHOWN_AFTER};
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("tool-calls");
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        let kind = Manifest::parse(
            r#"
kind = "tools"
display_name = "Tools"
version = "1"
min_engine = 55
[process]
launch = ["sh", "-c", "env > env.part; mv env.part env.txt; sleep 60"]
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
tool = "tool_name"
call = "tool_use_id"
[[hooks.event]]
name = "UserPromptSubmit"
state = "working"
[[hooks.event]]
name = "PreToolUse"
state = "working"
call = "start"
[[hooks.event]]
name = "PostToolUse"
state = "working"
call = "end"
[[hooks.event]]
name = "PostToolUseFailure"
state = "working"
call = "end"
[[hooks.event]]
name = "Stop"
state = "idle"
"#,
        )
        .unwrap();
        sup.register(kind);
        let t = Instant::now();
        let a = sup.start(&req(&repo, &root, "tools", "one"), t).unwrap();
        let file = sup.agents[&a].worktree.join("env.txt");
        let end = Instant::now() + Duration::from_secs(20);
        while !file.exists() {
            assert!(Instant::now() < end, "the run never wrote its environment");
            std::thread::sleep(Duration::from_millis(20));
        }
        let env = std::fs::read_to_string(&file).unwrap();
        for line in ["AGORA_HOOK_TOOL=tool_name", "AGORA_HOOK_CALL=tool_use_id"] {
            assert!(env.lines().any(|l| l == line), "{line}");
        }
        let token = sup.report_token(&a).unwrap();
        let mut seq = 0;
        let mut hook = |sup: &mut Supervisor, state: &str, event: &str, id: &str| {
            seq += 1;
            let report = HookReport {
                token: &token,
                state,
                seq,
                session: None,
            };
            sup.report_hook(&a, &report, t).unwrap();
            let said = Said {
                tool: Some("inbox_wait"),
                call: Some(id),
            };
            sup.note_tool_call(&a, Some(event), said, t, 5_000);
        };
        let said = |sup: &Supervisor| {
            let lines = sup.tool_lines(t + SHOWN_AFTER);
            lines.first().map(|l| (l.tool.clone(), l.since_ms))
        };
        let open = Some(("inbox_wait".to_string(), 5_000));
        hook(&mut sup, "working", "PreToolUse", "1");
        assert!(sup.tool_lines(t).is_empty(), "not before its ten seconds");
        assert_eq!(said(&sup), open);
        hook(&mut sup, "working", "PostToolUse", "1");
        assert_eq!(said(&sup), None, "its own end");
        for (state, event, why) in [
            ("working", "UserPromptSubmit", "a new prompt"),
            ("blocked", "PermissionRequest", "a question"),
            ("idle", "Stop", "the turn's end"),
            ("working", "Stop", "a stop the node held back"),
        ] {
            hook(&mut sup, "working", "PreToolUse", "2");
            assert_eq!(said(&sup), open);
            hook(&mut sup, state, event, "2");
            assert_eq!(said(&sup), None, "{why}");
            // Working again without a call says none either.
            hook(&mut sup, "working", "Other", "2");
            assert_eq!(said(&sup), None, "{why}");
        }
        // The state changed by no hook.
        hook(&mut sup, "working", "PreToolUse", "3");
        sup.report_state(&a, AgentState::Blocked).unwrap();
        sup.report_state(&a, AgentState::Working).unwrap();
        assert_eq!(said(&sup), None, "a state from elsewhere");
        // A call that failed, where the kind has an event for it, and a turn that goes on for minutes.
        hook(&mut sup, "working", "PreToolUse", "4");
        hook(&mut sup, "working", "PostToolUseFailure", "4");
        assert!(sup.tool_lines(t + 40 * SHOWN_AFTER).is_empty());
        // A kind that leaves some ends unsaid: only its named tools are shown, and any call that begins ends the one before.
        let kinds = &mut sup.kinds;
        let hooks = kinds.get_mut("tools").unwrap().manifest.hooks.as_mut();
        hooks.unwrap().ended_tools = Some(vec!["Bash".into()]);
        for (tools, line) in [
            (&["Bash"][..], Some("Bash")),
            (&["Bash", "apply_patch"], None),
            (&["view_image"], None),
            (&["view_image", "Bash"], Some("Bash")),
        ] {
            sup.note_tool_call(&a, Some("UserPromptSubmit"), Said::default(), t, 5_000);
            for (i, tool) in tools.iter().enumerate() {
                let id = format!("t{i}");
                let said = Said {
                    tool: Some(tool),
                    call: Some(&id),
                };
                sup.note_tool_call(&a, Some("PreToolUse"), said, t, 5_000);
            }
            let lines = sup.tool_lines(t + SHOWN_AFTER);
            assert_eq!(lines.first().map(|l| l.tool.as_str()), line, "{tools:?}");
            assert!(lines.len() < 2);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[cfg(unix)]
    fn a_verified_switch_keeps_the_old_id_when_the_report_or_owner_does_not_match() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("session-switch-owner");
        sup.cfg.limits.max_agents = Some(2);
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        let kind = Manifest::parse(
            r#"
kind = "switch"
display_name = "Switch"
version = "1"
min_engine = 1
[process]
launch = ["sh", "-c", "sleep 60"]
[session]
id_args = ["--session-id", "{session_id}"]
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
[[hooks.event]]
name = "SessionStart"
state = "idle"
"#,
        )
        .unwrap();
        sup.register(kind);
        let now = Instant::now();
        let a = sup
            .start(&req(&repo, &root, "switch", "first"), now)
            .unwrap();
        let b = sup
            .start(&req(&repo, &root, "switch", "second"), now)
            .unwrap();
        let held = sup.session_of(&a).unwrap();
        let other = sup.session_of(&b).unwrap();
        let token = sup.report_token(&a).unwrap();
        let second_token = sup.report_token(&b).unwrap();
        let fresh = "ddb9504f-9777-4af4-8e90-56ce9153e1a8";

        let report = HookReport {
            token: &token,
            state: "idle",
            seq: 4,
            session: Some(&held),
        };
        sup.report_hook(&a, &report, now).unwrap();
        let report = HookReport {
            seq: 5,
            session: Some(fresh),
            ..report
        };
        for (attempt, expected, reason) in [
            (
                HookReport {
                    token: &second_token,
                    ..report
                },
                held.as_str(),
                "token",
            ),
            (HookReport { seq: 4, ..report }, held.as_str(), "stale"),
            (
                HookReport {
                    session: Some("not-a-uuid"),
                    ..report
                },
                held.as_str(),
                "session",
            ),
            (
                HookReport {
                    session: Some(&other),
                    ..report
                },
                held.as_str(),
                "session",
            ),
            (
                HookReport {
                    session: Some(&other.to_ascii_uppercase()),
                    ..report
                },
                held.as_str(),
                "session",
            ),
            (report, "a-session-no-longer-held", "session"),
        ] {
            assert_eq!(
                sup.report_verified_session_switch(&a, &attempt, now, expected)
                    .unwrap_err(),
                reason
            );
            assert_eq!(sup.session_of(&a).as_deref(), Some(held.as_str()));
            assert_eq!(sup.session_of(&b).as_deref(), Some(other.as_str()));
        }
        sup.report_verified_session_switch(&a, &report, now, &held)
            .unwrap();
        assert_eq!(sup.session_of(&a).as_deref(), Some(fresh));
        sup.stop(&a).unwrap();
        sup.stop(&b).unwrap();
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-10311: a run taken up from the holder before its first report may name the id its earlier node launched under; its Stop stand
    /// is checked with the same token and launch-fork binding as its state reports.
    #[test]
    #[cfg(unix)]
    fn a_forked_take_ups_first_stand_uses_the_launch_fork_binding() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("stand-fork");
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        let kind = Manifest::parse(
            r#"
kind = "stand-fork"
display_name = "Stand fork"
version = "1"
min_engine = 34
[process]
launch = ["sh", "-c", "sleep 60"]
[session]
id_args = ["--session-id", "{session_id}"]
[mcp]
method = "env"
[mcp.env]
AGORA_MCP = "{mcp_command} mesh stdio"
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
[[hooks.event]]
name = "Stop"
state = "idle"
mail = "stop"
"#,
        )
        .unwrap();
        sup.register(kind);
        let now = Instant::now();
        let a = sup
            .start(&req(&repo, &root, "stand-fork", "one"), now)
            .unwrap();
        let held = sup.session_of(&a).unwrap();
        let token = sup.report_token(&a).unwrap();
        let fork = "ddb9504f-9777-4af4-8e90-56ce9153e1a8";
        sup.take_launch_fork(&a, fork);
        // Controls: the held session still stands, and a wrong token is refused even for the fork.
        assert!(sup
            .stand_facts(&a, Some((&token, Some(&held))), "Stop")
            .is_ok());
        assert_eq!(
            sup.stand_facts(&a, Some(("wrong", Some(fork))), "Stop"),
            Err("token")
        );
        // The forked run's first Stop stand names the id its earlier node launched under, before any report moved the held id.
        assert!(sup
            .stand_facts(&a, Some((&token, Some(fork))), "Stop")
            .is_ok());
        // Not when another agent holds that id by now.
        sup.cfg.limits.max_agents = Some(2);
        let b = sup
            .start(&req(&repo, &root, "stand-fork", "two"), now)
            .unwrap();
        sup.agents.get_mut(&b).unwrap().agent.session = Some(fork.into());
        assert_eq!(
            sup.stand_facts(&a, Some((&token, Some(fork))), "Stop"),
            Err("session")
        );
        let _ = sup.stop(&b);
        let _ = sup.stop(&a);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn live_stays_true_during_lock_free_stop_and_resume_windows_f2732() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("live-lockfree-f2732");
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "shell", "s"), Instant::now())
            .unwrap();
        assert!(sup.live(&id));
        let (_evs, ending) = sup.stop_detached(&id).unwrap();
        assert!(sup.still_ending(&id));
        assert!(sup.live(&id), "live() must stay true while still_ending");
        ending.finish();
        assert!(!sup.live(&id), "live() must be false once stopped");
        let step = sup.prepare_resume(&id, None).unwrap();
        assert!(sup.still_starting(&id));
        assert!(sup.live(&id), "live() must stay true while still_starting");
        drop(step);
        assert!(!sup.live(&id));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-11702: a stop ends what left the agent's process group but is still in its own scope (a tool's helpers that called setsid, as
    /// WrongStack's did): the fake agent starts two such helpers, then waits; after the stop and its grace the scope holds nothing. Linux
    /// with a user manager only (where agents get a scope of their own); skipped elsewhere.
    #[test]
    fn a_stop_ends_what_left_the_agents_group_in_its_own_scope() {
        if !agora_platform::PTY_SUPPORTED || !std::path::Path::new("/proc/self/cgroup").exists() {
            return;
        }
        let end = Instant::now() + Duration::from_secs(4);
        while !agora_platform::own_scopes() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        if !agora_platform::own_scopes() {
            eprintln!("t-11702: no scopes of their own here, skipped");
            return;
        }
        let (root, repo, mut sup) = rig("t11702-helpers");
        let fake = super::fake_agent_bin::path();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"helpers\"\ndisplay_name = \"H\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", \
                 \"'{fake}' --detached-helpers 2 --no-such-flag >/dev/null 2>&1; exec sleep 600\"]\n"
            ))
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "helpers", "h"), Instant::now())
            .unwrap();
        let pid = sup.terminal(&id).unwrap().pid();
        // The agent's own scope, with its shell, `sleep` and the two helpers in it.
        let until = Instant::now() + Duration::from_secs(20);
        let scope = loop {
            let scope = agora_platform::agent_scope_named(pid, id.as_str());
            let held = scope.as_ref().map_or(0, |s| {
                std::fs::read_to_string(s.dir.join("cgroup.procs")).map_or(0, |t| t.lines().count())
            });
            if held >= 3 || Instant::now() > until {
                break scope.expect("the agent runs in a scope named for it");
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let procs = || {
            std::fs::read_to_string(scope.dir.join("cgroup.procs")).map_or(0, |t| t.lines().count())
        };
        assert!(procs() >= 3, "the agent and its two helpers: {}", procs());
        sup.stop(&id).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while procs() > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(procs(), 0, "nothing is left in the stopped agent's scope");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-19510: this test runs itself again inside a scope named for an `agent-1`, as a node that agent runs, whose own `agent-1` got no
    /// scope and stands in the outer one. Its stop ends that agent and leaves the outer scope alive. Of two more in such a scope, the one
    /// this node did not start but the keeper held has it ended by a stop, and those started by a process in it have not,
    /// also once that process has gone.
    #[test]
    fn a_stop_never_ends_the_scope_of_an_agent_around_it() {
        use super::super::lifecycle::{scope_to_end, SCOPE_GRACE};
        const UNIT: &str = "AGORA_TEST_OUTER_SCOPE";
        let agent = AgentId::new("agent-1");
        if let Ok(unit) = std::env::var(UNIT) {
            let (root, repo, mut sup) = rig("t19510-inner");
            sup.register(
                agora_adapters::Manifest::parse(
                    "kind = \"still\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sleep\", \"600\"]\n",
                )
                .unwrap(),
            );
            let id = sup
                .start(&req(&repo, &root, "still", "s"), Instant::now())
                .unwrap();
            let pid = sup.terminal(&id).unwrap().pid();
            assert_eq!(id, agent);
            assert_eq!(agora_platform::stands_in_scope(pid, &unit), Some(true));
            // This process was started from outside the scope, but is the node itself.
            assert_eq!(scope_to_end(&agent, std::process::id(), None), None);
            sup.stop(&id).unwrap();
            std::thread::sleep(SCOPE_GRACE + Duration::from_secs(1));
            assert!(
                agora_platform::process_start_time(pid).is_none(),
                "the agent ended"
            );
            let _ = std::fs::remove_dir_all(&root);
            return;
        }
        let manager = std::env::consts::OS == "linux"
            && std::process::Command::new("systemctl")
                .args(["--user", "is-system-running"])
                .output()
                .is_ok_and(|o| !o.stdout.is_empty());
        if !manager {
            return;
        }
        let scoped = |n: u32| {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            // No process has this id: the node that named the scope is gone.
            let unit = format!("agora-agent-1-{nanos}-4194999-{n}.scope");
            let mut run = std::process::Command::new("systemd-run");
            run.args(["--user", "--scope", "--quiet", "--collect"])
                .arg(format!("--unit={unit}"));
            (unit, run)
        };
        let (unit, mut run) = scoped(1);
        let (_, module) = module_path!().split_once("::").unwrap();
        let out = run
            .args([
                "env",
                "-u",
                "XDG_RUNTIME_DIR",
                "-u",
                "DBUS_SESSION_BUS_ADDRESS",
            ])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg(format!(
                "{module}::a_stop_never_ends_the_scope_of_an_agent_around_it"
            ))
            .env(UNIT, &unit)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && said.contains("1 passed"),
            "{:?} {said} {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let (unit, mut run) = scoped(2);
        let mut kept = run
            .args(["sh", "-c", "sleep 60 >/dev/null 2>&1 & echo $!; sh -c 'sleep 60 >/dev/null 2>&1 & echo $!'; wait"])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let said = std::io::BufRead::lines(std::io::BufReader::new(kept.stdout.take().unwrap()));
        let pids: Vec<u32> = said.take(2).map(|l| l.unwrap().parse().unwrap()).collect();
        // The second one's starter ends at once: the user manager is its parent then, which stands in no scope.
        let (within, left) = (pids[0], pids[1]);
        let end = Instant::now() + Duration::from_secs(10);
        while agora_platform::starter_stands_in_scope(left, &unit) != Some(false) {
            assert!(Instant::now() < end, "its starter did not end");
            std::thread::sleep(Duration::from_millis(20));
        }
        let named = agora_platform::agent_scope_named(within, "agent-1").map(|s| s.unit);
        let (own, inner) = (
            scope_to_end(&agent, kept.id(), None).map(|(_, s)| s.unit),
            [within, left].map(|p| scope_to_end(&agent, p, None)),
        );
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", &unit])
            .status();
        let _ = kept.wait();
        assert_eq!(named.as_deref(), Some(unit.as_str()));
        assert_eq!(
            own.as_deref(),
            Some(unit.as_str()),
            "a kept agent's helpers end"
        );
        assert_eq!(inner, [None, None]);
    }

    /// A starts a helper in its scope but outside its process group. B uses the same helper
    /// before A stops and asks it for another reply after the scope grace period.
    #[test]
    fn a_stop_spares_a_shared_helper_only_when_the_kind_opts_out() {
        if !agora_platform::PTY_SUPPORTED || !std::path::Path::new("/proc/self/cgroup").exists() {
            return;
        }
        let end = Instant::now() + Duration::from_secs(4);
        while !agora_platform::own_scopes() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        if !agora_platform::own_scopes() {
            eprintln!("t-11976: no scopes of their own here, skipped");
            return;
        }
        let fake = super::fake_agent_bin::path();
        for cleanup in [true, false] {
            let (root, repo, mut sup) = rig(&format!("shared-{cleanup}"));
            sup.cfg.limits.max_agents = Some(2);
            let write = |name, text| std::fs::write(root.join(name), text).unwrap();
            write(
                "helper.toml",
                r#"
                [[frame]]
                text = "served A"
                wait_file = "a"
                [[frame]]
                text = "served B"
                wait_file = "before"
                [[frame]]
                text = "served B again"
                wait_file = "after"
            "#,
            );
            write(
                "client.toml",
                "[[frame]]\ntext = 'ready'\nwait_file = 'go'\n",
            );
            let mut start = |kind: &str, script: &str| {
                let dir = root.to_str().unwrap();
                sup.register(
                    Manifest::parse(&format!(
                        r#"
                    kind = "{kind}"
                    display_name = "Helpers"
                    version = "1"
                    min_engine = 48
                    [process]
                    end_own_scope = {cleanup}
                    launch = ["sh", "-ec", '{script}', "sh", "{dir}", "{fake}"]
                "#
                    ))
                    .unwrap(),
                );
                sup.start(&req(&repo, &root, kind, kind), Instant::now())
                    .unwrap()
            };
            let a = start(
                "first",
                r#"cd "$1"; touch a; setsid -f "$2" --script helper.toml </dev/null >replies 2>/dev/null; exec sleep 60"#,
            );
            let b = start(
                "second",
                r#"cd "$1"; touch before; "$2" --script client.toml; touch after; exec sleep 60"#,
            );
            let replies = || std::fs::read_to_string(root.join("replies")).unwrap_or_default();
            let wait = |what, done: &dyn Fn() -> bool| {
                let end = Instant::now() + Duration::from_secs(10);
                while !done() {
                    assert!(Instant::now() < end, "{what} (cleanup={cleanup})");
                    std::thread::sleep(Duration::from_millis(40));
                }
            };
            wait("both clients served", &|| replies().contains("served B"));
            let pid = sup.terminal(&a).unwrap().pid();
            let scope = agora_platform::agent_scope_named(pid, a.as_str()).unwrap();
            let count = || {
                std::fs::read_to_string(scope.dir.join("cgroup.procs"))
                    .map_or(0, |p| p.lines().count())
            };
            assert!(count() >= 2);
            sup.stop(&a).unwrap();
            if cleanup {
                wait("scope emptied", &|| count() == 0);
            } else {
                std::thread::sleep(super::super::lifecycle::SCOPE_GRACE + Duration::from_secs(1));
            }
            write("go", "");
            wait("B asked again", &|| root.join("after").exists());
            wait("helper finished", &|| count() == 0);
            sup.stop(&b).unwrap();
            assert_eq!(replies().contains("served B again"), !cleanup);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// t-11732: an adapter (a structured agent) runs in a scope of its own too, so a stop also ends the helpers it started that left its
    /// process group: the fake adapter starts two such helpers, then serves; after the stop and its grace the scope holds nothing. Linux
    /// with a user manager only (where agents get a scope of their own); skipped elsewhere.
    #[test]
    fn a_stop_ends_what_left_an_adapters_group_in_its_own_scope() {
        if !std::path::Path::new("/proc/self/cgroup").exists() {
            return;
        }
        let end = Instant::now() + Duration::from_secs(4);
        while !agora_platform::own_scopes() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        if !agora_platform::own_scopes() {
            eprintln!("t-11732: no scopes of their own here, skipped");
            return;
        }
        let (root, repo, mut sup) = rig("t11732-helpers");
        adapter_kind(
            &mut sup,
            "helpers",
            &["--detached-helpers".into(), "2".into()],
        );
        let id = sup
            .start(&req(&repo, &root, "helpers", "h"), Instant::now())
            .unwrap();
        let pid = sup
            .adapters
            .get(&id)
            .unwrap()
            .adapter
            .as_ref()
            .unwrap()
            .pid();
        // The adapter's own scope, with the adapter and its two helpers in it.
        let until = Instant::now() + Duration::from_secs(20);
        let scope = loop {
            let scope = agora_platform::agent_scope_named(pid, id.as_str());
            let held = scope.as_ref().map_or(0, |s| {
                std::fs::read_to_string(s.dir.join("cgroup.procs")).map_or(0, |t| t.lines().count())
            });
            if held >= 3 || Instant::now() > until {
                break scope.expect("the adapter runs in a scope named for its agent");
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let procs = || {
            std::fs::read_to_string(scope.dir.join("cgroup.procs")).map_or(0, |t| t.lines().count())
        };
        assert!(procs() >= 3, "the adapter and its two helpers: {}", procs());
        sup.stop(&id).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while procs() > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(procs(), 0, "nothing is left in the stopped adapter's scope");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-11854: a scoped adapter start that fails at once starts again outside a scope in the same call only when the scopes no longer
    /// work (the helper failed, as `systemd-run` does when the user manager went away after the node checked it); when they work the
    /// failure was the adapter's own, it is not started a second time, and the person sees its own error; a start that was never in a
    /// scope is never tried again. The "scoped" start is a program that ends in failure before it answers (the fake ACP agent's
    /// `--fail-at-start`), standing in for the helper; the scope check is given, so the process's own scope state is never touched.
    #[test]
    fn a_scoped_adapter_start_that_fails_at_once_starts_again_outside_a_scope_only_when_scopes_are_gone(
    ) {
        let (root, repo, _sup) = rig("t11854-retry");
        let fake = crate::supervisor::fake_agent_bin::path();
        let manifest = agora_adapters::Manifest::parse(&format!(
            "kind = \"k\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {}\n",
            serde_json::to_string(&[fake, "--adapter".to_string()]).unwrap()
        ))
        .unwrap();
        let spec = manifest.adapter.as_ref().unwrap();
        let unscoped =
            crate::supervisor::launch::adapter_config(spec, &repo, None, None, Vec::new(), None)
                .unwrap();
        let mut failing = unscoped.clone();
        failing.args = vec!["--acp".into(), "--fail-at-start".into()];
        // A second start of this one could not even spawn: its error would say so.
        let mut never = unscoped.clone();
        never.program = root.join("no-such-adapter");
        let agent = AgentId::new("agent-11854");
        let start = |scopes_now: fn() -> bool| crate::supervisor::launch::AdapterStart {
            agent: &agent,
            holder: None,
            checkout_root: &repo,
            worktree: &repo,
            resume: None,
            mesh: None,
            folder: None,
            enforceable: false,
            hold: false,
            runs: &|_| (),
            scopes_now,
        };
        let launch = crate::supervisor::launch::launch_adapter_with;
        // (a) The helper failed (the scopes are gone): started again as it was, in the same call, and it runs.
        let (adapter, session, ..) =
            launch(&start(|| false), failing.clone(), Some(unscoped), None)
                .expect("the start outside a scope runs");
        assert!(!session.is_empty(), "the adapter's session opened");
        crate::supervisor::launch::discard_adapter(adapter, None);
        // (c) Never in a scope: never tried again, whatever the scopes say; its error is the adapter's own.
        let own = launch(&start(|| false), failing.clone(), None, None)
            .err()
            .expect("a start that fails is not made to succeed");
        // (b) The scopes work: the failure was the adapter's, which is not started a second time (a second start of `never` could
        // not even spawn, and would say so), and the person sees the adapter's own error.
        let e = launch(&start(|| true), failing, Some(never), None)
            .err()
            .expect("the adapter's own failure is the person's");
        assert_eq!(
            format!("{e:?}"),
            format!("{own:?}"),
            "no second start was tried"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-11894: an adapter whose own environment (here its manifest's) already names the way to the user's manager is not put in a
    /// scope: the node's check of the scopes goes its own way and cannot tell whether the adapter's reaches the manager. With the bus
    /// pointed at nothing, a scoped start would fail at every start while that check says yes; started as it is, it runs. Only where
    /// this machine gives agents scopes of their own (else nothing is wrapped, and the test says it did not run).
    #[test]
    fn an_adapter_whose_own_environment_names_the_user_managers_way_is_not_put_in_a_scope() {
        if !agora_platform::own_scopes_now() {
            eprintln!("skipped: no scopes of their own for agents on this machine");
            return;
        }
        let (root, repo, _sup) = rig("t11894-own-env");
        let fake = crate::supervisor::fake_agent_bin::path();
        let command = serde_json::to_string(&[fake, "--adapter".to_string()]).unwrap();
        let parse = |env: &str| {
            agora_adapters::Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n{env}"
            ))
            .unwrap()
        };
        let elsewhere = parse(
            "env = { XDG_RUNTIME_DIR = \"/nonexistent-agora-t11894\", DBUS_SESSION_BUS_ADDRESS = \"unix:path=/nonexistent-agora-t11894/bus\" }\n",
        );
        let plain = parse("");
        let agent = AgentId::new("agent-11894");
        let config = |m: &agora_adapters::Manifest| {
            crate::supervisor::launch::adapter_config(
                m.adapter.as_ref().unwrap(),
                &repo,
                None,
                None,
                Vec::new(),
                None,
            )
            .unwrap()
        };
        // The same adapter without those variables is put in a scope here: the check below is not one that never wraps.
        let mut wrapped = config(&plain);
        assert!(crate::supervisor::launch::in_own_scope(
            &agent,
            &mut wrapped
        ));
        let mut own = config(&elsewhere);
        let before = own.clone();
        assert!(!crate::supervisor::launch::in_own_scope(&agent, &mut own));
        assert_eq!(own.program, before.program);
        assert_eq!(own.args, before.args);
        // And its start runs, where in a scope it would fail at every start.
        let (adapter, session, ..) = crate::supervisor::launch::launch_adapter(
            &agent,
            None,
            elsewhere.adapter.as_ref().unwrap(),
            &repo,
            &repo,
            None,
            None,
            None,
            Vec::new(),
            None,
            None,
            None,
            false,
            false,
            &|_| (),
        )
        .expect("an adapter with its own way to the manager starts");
        assert!(!session.is_empty(), "the adapter's session opened");
        crate::supervisor::launch::discard_adapter(adapter, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-11894's terminal half: a terminal agent whose own environment (here its kind's) already names the way to the user's manager is
    /// not put in a scope, as an adapter is not: the node's check of the scopes goes its own way, so a start failing in its scope would
    /// be restarted in one again and again. The same kind without those variables is put in one here, so the check is not one that never
    /// wraps. Only where this machine gives agents scopes of their own (else the test says it did not run).
    #[test]
    fn a_terminal_agent_whose_own_environment_names_the_user_managers_way_is_not_put_in_a_scope() {
        if !agora_platform::own_scopes_now() {
            eprintln!("skipped: no scopes of their own for agents on this machine");
            return;
        }
        let (root, repo, mut sup) = rig("t11894-terminal");
        let kind = |name: &str, env: &str| {
            Manifest::parse(&format!(
                "kind = \"{name}\"\ndisplay_name = \"T\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\"]\n{env}"
            ))
            .unwrap()
        };
        sup.register(kind("plain", ""));
        sup.register(kind(
            "elsewhere",
            "env = { XDG_RUNTIME_DIR = \"/nonexistent-agora-t11894\", DBUS_SESSION_BUS_ADDRESS = \"unix:path=/nonexistent-agora-t11894/bus\" }\n",
        ));
        let id = AgentId::new("agent-11894");
        let extras = Extras::default();
        // The launch as the start hands it on (the kind's, resolved before the plan).
        let argv = ["sh".to_string(), "-c".to_string(), "sleep 60".to_string()];
        let started = |kind: &str| {
            sup.plan_terminal(&id, "p", kind, &argv, &repo, &extras)
                .unwrap()
                .scoped_start()
                .unwrap()
        };
        let (plain, helper) = started("plain");
        assert!(
            plain && agora_platform::is_scope_helper(&helper),
            "{helper}"
        );
        let (own, program) = started("elsewhere");
        assert!(
            !own && !agora_platform::is_scope_helper(&program),
            "started as it is: {program}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5903: a start between its steps holds its place among the limits until it is dropped, also when the step without the lock
    /// panics: the place is let go without the lock, and the next start goes through.
    #[test]
    fn a_start_that_panics_making_its_worktree_lets_its_place_go() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("panic");
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let asked = crate::launch_options::Requested::default();
        let one = req(&repo, &root, "shell", "one");
        let Ok(p) = sup.prepare_start(&one, start_checkout(&repo), &asked) else {
            panic!("not a start with a worktree");
        };
        let two = req(&repo, &root, "shell", "two");
        assert!(matches!(
            sup.prepare_start(&two, start_checkout(&repo), &asked),
            Err(SupervisorError::ResourceLimit { .. })
        ));
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _p = p;
            panic!("in the worktree step");
        }));
        assert!(unwound.is_err());
        let id = sup.start(&two, Instant::now()).unwrap();
        assert!(sup.terminal(&id).is_some());
        sup.stop(&id).unwrap();
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5903: a start refused in its last step, for what changed while its worktree was made without the lock (the kind is no longer
    /// known, the node began to stop, its checkout is being removed), leaves nothing behind (no worktree, no branch), and its place is
    /// let go.
    #[test]
    fn a_start_refused_after_its_worktree_gives_it_back() {
        refused_after_its_worktree("kind", |sup, _| {
            sup.kinds.remove("shell");
        });
        refused_after_its_worktree("shutdown", |sup, _| sup.shutdown());
        refused_after_its_worktree("removing", |sup, root| {
            let data = root.join("data");
            let w = crate::workspaces::Workspaces::open(&data, &root.join("wt")).unwrap();
            sup.set_workspaces(Arc::new(w));
            // A removal claim that cannot be read could be any workspace's: every folder is refused as being removed.
            std::fs::write(data.join(crate::workspaces::DIR).join("x.claim"), "?").unwrap();
        });
    }

    fn refused_after_its_worktree(
        name: &str,
        meanwhile: impl FnOnce(&mut Supervisor, &std::path::Path),
    ) {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig(&format!("refused-{name}"));
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let asked = crate::launch_options::Requested::default();
        let one = req(&repo, &root, "shell", "gone");
        let Ok(p) = sup.prepare_start(&one, start_checkout(&repo), &asked) else {
            panic!("not a start with a worktree");
        };
        let made = p.make_worktree();
        assert!(root.join("wt/gone").is_dir(), "the worktree was made");
        meanwhile(&mut sup, &root);
        let failed = sup.finish_start(p, made, Instant::now()).unwrap_err();
        let error = failed.undo();
        assert!(
            matches!(
                (name, &error),
                ("kind", SupervisorError::UnknownKind(_))
                    | ("shutdown", SupervisorError::ShuttingDown(_))
                    | ("removing", SupervisorError::FolderMoved)
            ),
            "{name}: {error:?}"
        );
        assert!(
            !root.join("wt/gone").exists(),
            "the worktree was given back"
        );
        assert_eq!(git(&repo, &["branch", "--list", "agent/gone"]).trim(), "");
        assert_eq!(
            sup.pending_starts.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn shell(sup: &mut Supervisor) {
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
    }

    /// t-15390: prompts refused in a startup window are told of once, when the window is over, and not at all once one was entered; a
    /// window that began anew (a restart) ends the one before and counts from zero.
    #[test]
    fn a_startup_window_with_only_refused_prompts_is_told_of_once_when_it_is_over() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("refused");
        shell(&mut sup);
        let start = Instant::now();
        let id = sup
            .start(&req(&repo, &root, "shell", "one"), start)
            .unwrap();
        let over = start + crate::spawn::PROMPT_WAIT + Duration::from_secs(1);
        let no = Some(("not_ready", None));
        assert!(sup.startup_unsent(over).is_empty(), "nothing was refused");

        sup.startup_done(&id, false, no);
        sup.startup_done(&id, false, no);
        assert!(sup.startup_unsent(start).is_empty(), "the window is open");
        let told = sup.startup_unsent(over);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].contains("window=passed refused=2 reason=not_ready"),
            "{told:?}"
        );
        assert!(sup.startup_unsent(over).is_empty(), "told once");

        sup.startup_done(&id, false, no);
        sup.agents.get_mut(&id).unwrap().startup = Some(start + Duration::from_secs(5));
        sup.startup_done(&id, false, None);
        let told = sup.startup_unsent(start);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("window=ended refused=1"), "{told:?}");

        sup.startup_done(&id, false, no);
        sup.startup_done(&id, true, None);
        assert!(sup.startup_unsent(over).is_empty(), "one was entered");
        let _ = sup.stop(&id);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6088 B: between its launch's preparation and its put-back (its process spawned without the lock), a starting agent is in no
    /// list: a stop for its id answers `not_found`, as while the whole start held the lock, and the start puts it in afterwards. It
    /// keeps its place among the limits all along (`max_agents = 1`: a second start is refused), and its mesh connections are held
    /// (`NotNow`) until the put-back, then judged by its process.
    #[test]
    fn a_starting_agent_is_in_no_list_until_its_put_back_and_a_stop_of_it_is_not_found() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("starting");
        shell(&mut sup);
        let asked = crate::launch_options::Requested::default();
        let one = req(&repo, &root, "shell", "one");
        let Ok(p) = sup.prepare_start(&one, start_checkout(&repo), &asked) else {
            panic!("not a start with a worktree");
        };
        let made = p.make_worktree();
        let mut launch = sup.prepare_launch(p, made).unwrap();
        let id = launch.id().clone();
        let check = |sup: &mut Supervisor| {
            assert!(sup.still_starting(&id));
            assert_eq!(sup.starting(), vec![id.clone()]);
            assert!(!sup.list().iter().any(|v| v.id == id));
            assert!(matches!(sup.stop(&id), Err(SupervisorError::NotFound(_))));
            assert!(matches!(sup.mesh_root(&id), MeshRoot::NotNow));
            let two = req(&repo, &root, "shell", "two");
            assert!(matches!(
                sup.prepare_start(&two, start_checkout(&repo), &asked),
                Err(SupervisorError::ResourceLimit { .. })
            ));
        };
        check(&mut sup);
        let spawned = launch.spawn();
        assert!(spawned.is_ok(), "{:?}", spawned.as_ref().err());
        check(&mut sup);
        let put = sup.put_back(launch, spawned, Instant::now()).unwrap();
        assert_eq!(put, id);
        assert!(!sup.still_starting(&id));
        assert!(sup.list().iter().any(|v| v.id == id && v.running));
        // t-6003 S3b-3c-3: the lists made while it started kept what its launch noted under the lock: its confinement level (each
        // flow check of it reads that) and its account.
        let view = sup.list().into_iter().find(|v| v.id == id).unwrap();
        assert!(
            view.confinement.is_some(),
            "the launch's level survives the lists made while it started"
        );
        assert!(
            view.account.is_some(),
            "and so does its account (`\"\"`: its ordinary configuration)"
        );
        let pid = sup.terminal(&id).unwrap().pid();
        assert!(matches!(sup.mesh_root(&id), MeshRoot::Process(p) if p == pid));
        assert_eq!(
            sup.pending_starts.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        sup.stop(&id).unwrap();
        assert!(!agora_platform::process_exists(pid));
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6088 B: a start refused at its put-back, for what changed while its process was spawned without the lock (the kind is no
    /// longer known, the node began to stop, its checkout is being removed), ends that process and leaves nothing behind (no worktree,
    /// no branch, no mark), and its place is let go.
    #[test]
    fn a_start_refused_at_its_put_back_ends_its_process_and_gives_its_worktree_back() {
        refused_at_put_back("kind", |sup, _| {
            sup.kinds.remove("shell");
        });
        refused_at_put_back("shutdown", |sup, _| sup.shutdown());
        refused_at_put_back("removing", |sup, root| {
            let data = root.join("data");
            let w = crate::workspaces::Workspaces::open(&data, &root.join("wt")).unwrap();
            sup.set_workspaces(Arc::new(w));
            std::fs::write(data.join(crate::workspaces::DIR).join("x.claim"), "?").unwrap();
        });
    }

    /// t-6088 B, measured (`cargo test -p agora-node --lib -- --ignored measure_the_supervisors_waits_while_terminal_agents_start
    /// --nocapture`): a probe takes the supervisor's lock every 2 ms while 40 terminal agents start, 5 ms apart (a fair turn for the
    /// probe: std's mutex is not fair), each start's worktree made without the lock in both ways (t-5903); its process spawned under
    /// the lock ("under", [`Supervisor::finish_start`], as before) or without it ("without", t-6088 B). Interleaved twice.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_the_supervisors_waits_while_terminal_agents_start() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        measure_starts("terminal", "shell", 40, shell);
    }

    /// t-6088 B2, measured as [`measure_the_supervisors_waits_while_terminal_agents_start`]: 20 adapter agents of the fake adapter
    /// (its process, `initialize` and session start), their handshake run under the lock ("under") or without it ("without").
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_the_supervisors_waits_while_adapter_agents_start() {
        measure_starts("adapter", "fake", 20, |sup| adapter_kind(sup, "fake", &[]));
        // An agent slow to begin (its session's start answered 2 s late, `--slow-start`), as a real one is.
        measure_starts("slow adapter", "slow", 4, |sup| {
            adapter_kind(sup, "slow", &["--slow-start".into()])
        });
    }

    fn measure_starts(label: &str, kind: &str, n: usize, register: impl Fn(&mut Supervisor)) {
        fn percentile(sorted: &[Duration], p: f64) -> Duration {
            if sorted.is_empty() {
                return Duration::ZERO;
            }
            let at = ((sorted.len() - 1) as f64 * p).round() as usize;
            sorted[at.min(sorted.len() - 1)]
        }
        // As a node's agents start: in a systemd scope of their own where the system offers one (its answer comes off the start path).
        let end = Instant::now() + Duration::from_secs(4);
        while !agora_platform::own_scopes()
            && std::path::Path::new("/proc/self/cgroup").exists()
            && Instant::now() < end
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("t-6088 starts: own scopes {}", agora_platform::own_scopes());
        for round in 0..2 {
            for without in [false, true] {
                let way = if without { "without" } else { "under" };
                let (root, repo, mut sup) = rig(&format!("measure-{label}-{round}-{way}"));
                register(&mut sup);
                sup.cfg.limits.max_agents = None;
                let sup = Arc::new(Mutex::new(sup));
                let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let probe = {
                    let (sup, stop) = (Arc::clone(&sup), Arc::clone(&stop));
                    std::thread::spawn(move || {
                        let mut waits = Vec::new();
                        while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                            let at = Instant::now();
                            drop(sup.lock().unwrap());
                            waits.push(at.elapsed());
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        waits
                    })
                };
                let asked = crate::launch_options::Requested::default();
                let began = Instant::now();
                let mut ids = Vec::new();
                // Per start: how long its last step held the lock (both ways), and how long its spawn ran without it.
                let (mut held, mut unlocked) = (Vec::new(), Vec::new());
                for i in 0..n {
                    let r = req(&repo, &root, kind, &format!("m{i}"));
                    let step = sup
                        .lock()
                        .unwrap()
                        .prepare_start(&r, start_checkout(&repo), &asked);
                    let Ok(p) = step else {
                        panic!("the start was refused");
                    };
                    let made = p.make_worktree();
                    let id = if without {
                        let mut guard = sup.lock().unwrap();
                        let at = Instant::now();
                        let prepared = guard.prepare_launch(p, made);
                        let mut lock = at.elapsed();
                        drop(guard);
                        let mut launch = prepared.unwrap();
                        let at = Instant::now();
                        let spawned = launch.spawn();
                        unlocked.push(at.elapsed());
                        let mut guard = sup.lock().unwrap();
                        let at = Instant::now();
                        let id = guard.put_back(launch, spawned, Instant::now()).unwrap();
                        lock += at.elapsed();
                        held.push(lock);
                        id
                    } else {
                        let mut guard = sup.lock().unwrap();
                        let at = Instant::now();
                        let id = guard.finish_start(p, made, Instant::now()).unwrap();
                        held.push(at.elapsed());
                        id
                    };
                    ids.push(id);
                    std::thread::sleep(Duration::from_millis(5));
                }
                let total = began.elapsed();
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                let mut waits = probe.join().unwrap();
                waits.sort();
                held.sort();
                unlocked.sort();
                eprintln!(
                    "t-6088 starts: {label} round {round} {way}: lock held per start p50={:?} p90={:?} max={:?}; spawn without it p50={:?} p90={:?}",
                    percentile(&held, 0.5),
                    percentile(&held, 0.9),
                    held.last().copied().unwrap_or_default(),
                    percentile(&unlocked, 0.5),
                    percentile(&unlocked, 0.9),
                );
                eprintln!(
                    "t-6088 starts: {label} round {round} {way}: {n} starts in {total:?}; probe waits n={} p50={:?} p90={:?} p99={:?} max={:?}",
                    waits.len(),
                    percentile(&waits, 0.5),
                    percentile(&waits, 0.9),
                    percentile(&waits, 0.99),
                    waits.last().copied().unwrap_or_default(),
                );
                {
                    let mut sup = sup.lock().unwrap();
                    for id in &ids {
                        let _ = sup.stop(id);
                    }
                }
                drop(sup);
                let _ = std::fs::remove_dir_all(&root);
            }
        }
    }

    /// An adapter kind of the fake agent, its adapter started with `args`.
    fn adapter_kind(sup: &mut Supervisor, kind: &str, args: &[String]) {
        let mut command = vec![
            crate::supervisor::fake_agent_bin::path(),
            "--adapter".to_string(),
        ];
        command.extend(args.iter().cloned());
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = {kind:?}\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {}\n",
                serde_json::to_string(&command).unwrap()
            ))
            .unwrap(),
        );
    }

    /// ADR-0197 (agent-249's S1): a recipe goes to the run it was noted for and to no other: noted then told, bound; a run told
    /// without one drops an earlier run's; an end drops it; a later run told after a note takes that note.
    #[test]
    fn a_jobs_recipe_belongs_to_the_run_it_was_noted_for() {
        let id = AgentId::new("agent-1");
        let r = |v: &str| crate::jobs::env::Recipe {
            add: vec![("V".into(), v.into())],
            ..Default::default()
        };
        let no_logins = Vec::new;
        let mut j = super::JobEnvs::default();
        j.note(&id, r("1"));
        assert!(j.of(&id).is_none(), "noted, not yet a run's");
        j.told(&id, Some([1; 16]), None, &no_logins);
        assert_eq!(j.of(&id), Some(&r("1")));
        j.told(&id, Some([1; 16]), None, &no_logins);
        assert_eq!(j.of(&id), Some(&r("1")), "the same run told again keeps it");
        j.told(&id, Some([2; 16]), None, &no_logins);
        assert!(j.of(&id).is_none(), "a run told without a launch drops it");
        j.note(&id, r("3"));
        j.told(&id, Some([3; 16]), None, &no_logins);
        assert_eq!(j.of(&id), Some(&r("3")));
        j.told(&id, None, None, &no_logins);
        assert!(j.of(&id).is_none(), "an end drops it");
        j.note(&id, r("4"));
        j.told(&id, Some([4; 16]), None, &no_logins);
        assert_eq!(
            j.of(&id),
            Some(&r("4")),
            "a note without a run yet, then its run"
        );
    }

    /// ADR-0197 (agent-249's M1, M5): a run's recipe is kept in the node's data while jobs are on, and the next node, told the same run
    /// without a launch (the holder kept it), takes it; another run never does (and its stale file goes); an end never removes it (a
    /// node that stops lets its held agents go); the start's sweep keeps only the runs taken up.
    #[test]
    fn a_runs_recipe_outlives_its_node_for_that_run_only() {
        let data = std::env::temp_dir().join(format!("agora-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let (a, b) = (AgentId::new("agent-1"), AgentId::new("agent-2"));
        let r = |v: &str| crate::jobs::env::Recipe {
            add: vec![("V".into(), v.into())],
            ..Default::default()
        };
        let no_logins = Vec::new;
        let mut first = super::JobEnvs::default();
        first.note(&a, r("a"));
        first.told(&a, Some([1; 16]), Some(&data), &no_logins);
        first.note(&b, r("b"));
        first.told(&b, Some([2; 16]), Some(&data), &no_logins);
        // The node stops: its runs end in its memory, never in its data.
        first.told(&a, None, Some(&data), &no_logins);
        assert!(data.join("jobs/env/agent-1").exists());
        // The next node takes up agent-1's run (the same run) and agent-2 as another process.
        let mut next = super::JobEnvs::default();
        next.told(&a, Some([1; 16]), Some(&data), &no_logins);
        assert_eq!(
            next.of(&a),
            Some(&r("a")),
            "the same run takes its kept recipe"
        );
        next.told(&b, Some([9; 16]), Some(&data), &no_logins);
        assert!(next.of(&b).is_none(), "another run never does");
        assert!(
            !data.join("jobs/env/agent-2").exists(),
            "and its stale file goes"
        );
        // Jobs off: nothing is written or read.
        let mut off = super::JobEnvs::default();
        off.note(&b, r("b"));
        off.told(&b, Some([3; 16]), None, &no_logins);
        assert!(!data.join("jobs/env/agent-2").exists());
        // The start's sweep keeps only the runs taken up with their recipe, and a crash's leftover goes.
        std::fs::write(data.join("jobs/env/.agent-5.tmp"), b"x").unwrap();
        crate::jobs::env::sweep_kept(&data, |a| next.bound_agents().iter().any(|b| b == a));
        let left: Vec<String> = std::fs::read_dir(data.join("jobs/env"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(left, vec!["agent-1".to_string()]);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// ADR-0197 (agent-249's (C)) and ADR-0169 Amendment E: a job, and a flow's check, of a run taken up from the holder (no level
    /// recorded by this node) is confined as the session ledger says that very run was launched: the ledger's level for this run and the
    /// node's now agree, or it is refused; another run's entry, an unknown level or none at all are refused. Here the node runs agents
    /// unconfined; the confined arm is `flow_check_confinement_tests`.
    #[test]
    fn a_taken_up_runs_check_is_confined_as_the_ledger_says_its_run_was_launched() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("jobs-taken-up-level");
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "shell", "s"), Instant::now())
            .unwrap();
        let v = sup.list().into_iter().find(|v| v.id == id).unwrap();
        let run = sup.agents.get(&id).unwrap().run_id.unwrap();
        // As a run the holder kept: this node recorded no level for it.
        sup.launched_levels.lock().unwrap().remove(&id);
        let job = |sup: &Supervisor, ledger: Option<([u8; 16], &str)>| {
            sup.check_confinement(
                &id,
                &v.project,
                &v.kind,
                &v.worktree,
                ledger.map(|(r, l)| (r, l.to_string())),
            )
        };
        let refused = |c: CheckConfinement| matches!(c, CheckConfinement::Refused);
        assert!(
            matches!(job(&sup, Some((run, "off"))), CheckConfinement::Unconfined),
            "the ledger's level for this run is the node's now"
        );
        assert!(
            refused(job(&sup, Some((run, "worktree")))),
            "launched otherwise than the node confines now"
        );
        assert!(refused(job(&sup, None)), "no level recorded");
        // Confined, taken up: the profile its kind gets now, its folder writable; the other levels are refused.
        sup.set_sandbox(crate::sandbox::SandboxPolicy {
            level: crate::sandbox::Level::Worktree,
            ..Default::default()
        });
        let now = |level: &str| {
            sup.check_confinement(
                &id,
                &v.project,
                &v.kind,
                &v.worktree,
                Some((run, level.to_string())),
            )
        };
        match now("worktree") {
            CheckConfinement::Confined(profile, _file) => {
                assert!(profile.write.iter().any(|w| w == &v.worktree) && !profile.offline);
            }
            _ => panic!("the level it was launched with is the node's now"),
        }
        for level in ["off", "worktree-offline"] {
            assert!(refused(now(level)), "{level}");
        }
        sup.set_sandbox(crate::sandbox::SandboxPolicy::default());
        assert!(
            refused(job(&sup, Some(([9; 16], "off")))),
            "another run's entry"
        );
        assert!(
            refused(job(&sup, Some((run, "OFF")))),
            "a level this node does not know"
        );
        sup.stop(&id).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0197 (agent-249's S1 b): a terminal agent's every launch gives its run a recipe too: a start, a restart after it ended, a
    /// resume; a run told without a launch and a stopped one have none.
    #[test]
    fn every_terminal_launch_gives_its_run_a_jobs_recipe() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("jobs-terminal-recipe");
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "shell", "s"), Instant::now())
            .unwrap();
        assert!(sup.job_env(&id).is_some(), "a start");
        sup.notify_run(&id, "", Some([9; 16]));
        assert!(sup.job_env(&id).is_none(), "a run the node did not launch");
        sup.stop(&id).unwrap();
        assert!(sup.job_env(&id).is_none(), "a stopped one");
        let mut events = Vec::new();
        sup.restart(&id, Instant::now(), &mut events);
        assert!(
            sup.job_env(&id).is_some(),
            "a restart after it ended: {events:?}"
        );
        sup.stop(&id).unwrap();
        sup.resume(&id, Instant::now()).unwrap();
        assert!(sup.job_env(&id).is_some(), "a resume");
        sup.stop(&id).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-12146: a run's kept job recipe goes at the run's real end, a stop or its process's own end seen by a tick, and only that run's:
    /// the file is named by the agent, so the recipe a restart's launch keeps for the next run stays, even when the old run's end is
    /// told after it. A node that stops removes none (the runs of the agents it lets go go on in the holder).
    #[test]
    fn a_runs_kept_recipe_goes_at_its_real_end_only() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("jobs-kept-end");
        let data = root.join("node-data");
        std::fs::create_dir_all(&data).unwrap();
        sup.jobs_data = Some(data.clone());
        // A fake agent that stays, and one that ends at once (`--write-args` with no file), so it is restarted.
        for (kind, arg) in [("stays", "--linger"), ("quits", "--write-args")] {
            let launch = serde_json::to_string(&[
                crate::supervisor::fake_agent_bin::path(),
                arg.to_string(),
            ])
            .unwrap();
            sup.register(
                agora_adapters::Manifest::parse(&format!(
                    "kind = \"{kind}\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"
                ))
                .unwrap(),
            );
        }
        let kept_run = |sup: &Supervisor, id: &AgentId| {
            let run = sup.agents.get(id).and_then(|e| e.run_id).unwrap();
            crate::jobs::env::kept(&data, id.as_str(), &run, &[]).map(|r| r.is_some())
        };
        let file = |id: &AgentId| data.join("jobs").join("env").join(id.as_str());
        // A stop.
        let stopped = sup
            .start(&req(&repo, &root, "stays", "s"), Instant::now())
            .unwrap();
        assert_eq!(
            kept_run(&sup, &stopped),
            Ok(true),
            "a launch keeps its run's recipe"
        );
        sup.stop(&stopped).unwrap();
        assert!(!file(&stopped).exists(), "a stop is its run's end");
        // Its process's own end, then the restart's new run.
        let quits = sup
            .start(&req(&repo, &root, "quits", "q"), Instant::now())
            .unwrap();
        let first = sup.agents.get(&quits).and_then(|e| e.run_id).unwrap();
        let mut seen = Vec::new();
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until && sup.agents.get(&quits).and_then(|e| e.run_id) == Some(first)
        {
            let events = sup.tick(Instant::now());
            if events
                .iter()
                .any(|e| matches!(e, SupervisorEvent::Exited { .. }))
            {
                assert!(
                    !file(&quits).exists(),
                    "its process's own end is its run's end"
                );
            }
            seen.extend(events);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            seen.iter()
                .any(|e| matches!(e, SupervisorEvent::Exited { .. })),
            "{seen:?}"
        );
        assert_eq!(
            kept_run(&sup, &quits),
            Ok(true),
            "the restart's run keeps its own: {seen:?}"
        );
        // The old run's end told after the new run's launch takes nothing of the new run's.
        sup.job_env
            .lock()
            .unwrap()
            .ended(&quits, &first, Some(&data));
        assert_eq!(
            kept_run(&sup, &quits),
            Ok(true),
            "a late end of an earlier run"
        );
        assert!(sup.job_env(&quits).is_some());
        sup.stop(&quits).unwrap();
        // A node that stops.
        let held = sup
            .start(&req(&repo, &root, "stays", "h"), Instant::now())
            .unwrap();
        sup.shutdown();
        assert!(
            file(&held).exists(),
            "a node's stop is no run's end: the next node takes it up"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0197 (t-11275, agent-249's M2-M4): every way an adapter agent is launched (a start in a checkout, a start in a selected
    /// folder, a restart, a resume) gives the run it starts how its jobs get their environment, and only that run: one told without a
    /// launch (as one taken up after a node restart) has none. The jobs' variables are the adapter's own clean environment (its exact
    /// builder, `held_env`, on the same node environment) less the logins, even one the kind's own `[adapter] env` names.
    #[test]
    fn every_adapter_launch_gives_its_run_a_jobs_recipe_and_only_that_run() {
        let (root, repo, mut sup) = rig("jobs-adapter-recipe");
        sup.cfg.limits.max_agents = None;
        let command = serde_json::to_string(&[
            crate::supervisor::fake_agent_bin::path(),
            "--adapter".to_string(),
        ])
        .unwrap();
        let manifest = agora_adapters::Manifest::parse(&format!(
            "kind = \"jobs\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 4\n[adapter]\ncommand = {command}\n\
             env = {{ KIND_VAR = \"k\", ANTHROPIC_API_KEY = \"named-by-the-kind\" }}\n[accounts]\ncredential_env = [\"ANTHROPIC_API_KEY\"]\n"
        ))
        .unwrap();
        let spec = manifest.adapter.clone().unwrap();
        sup.register(manifest);
        let has_recipe = |sup: &Supervisor, id: &AgentId| sup.job_env(id).is_some();
        // A start in a checkout.
        let id = sup
            .start(&req(&repo, &root, "jobs", "first"), Instant::now())
            .unwrap();
        let recipe = sup
            .job_env(&id)
            .expect("a started adapter's run has a recipe");
        assert_eq!(
            recipe.base,
            crate::jobs::env::Base::Clean { confined: false }
        );
        // Its jobs' names are its adapter's own, by the adapter's own builder, less the login the kind's file names.
        let config =
            crate::supervisor::launch::adapter_config(&spec, &repo, None, None, Vec::new(), None)
                .unwrap();
        let held: std::collections::BTreeSet<String> =
            agora_adapters::host::Adapter::held_env(&config)
                .unwrap()
                .into_iter()
                .map(|(k, _)| k)
                .filter(|k| k != "ANTHROPIC_API_KEY")
                .collect();
        let job: std::collections::BTreeSet<String> = recipe
            .compose(std::env::vars_os())
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(job, held);
        // Windows spells it `Path`: the name is compared as the system compares it.
        assert!(
            job.contains("KIND_VAR") && job.iter().any(|n| n.eq_ignore_ascii_case("PATH")),
            "{job:?}"
        );
        // A run told without a launch (as one taken up after a node restart) has none; a launch's own run keeps its.
        sup.notify_run(&id, "", Some([9; 16]));
        assert!(
            !has_recipe(&sup, &id),
            "a run the node did not launch has no recipe"
        );
        // A restart notes one for its new run.
        let mut events = Vec::new();
        sup.restart_adapter(&id, Instant::now(), &mut events);
        wait_for("the restarted adapter", || {
            sup.tick(Instant::now());
            sup.list().iter().any(|v| v.id == id && v.running)
        });
        assert!(has_recipe(&sup, &id), "a restart's run has a recipe");
        // A resume of a stopped one notes one for its new run; the stop leaves none.
        sup.stop(&id).unwrap();
        assert!(!has_recipe(&sup, &id), "an ended run keeps no recipe");
        sup.resume(&id, Instant::now()).unwrap();
        assert!(has_recipe(&sup, &id), "a resume's run has a recipe");
        // A start in a selected folder.
        let folder = root.join("chosen");
        std::fs::create_dir_all(&folder).unwrap();
        let other = sup
            .start_in_directory(
                &StartRequest {
                    kind: "jobs".into(),
                    checkout: folder.clone(),
                    worktree_root: folder,
                    name: "chosen".into(),
                    base: None,
                },
                agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
                Instant::now(),
            )
            .unwrap();
        assert!(has_recipe(&sup, &other), "a start in a folder has a recipe");
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// AgentStart's steps as `control::execute` runs them, each taking the lock only for itself.
    fn start_as_the_node_does(
        sup: &Mutex<Supervisor>,
        r: &StartRequest,
    ) -> Result<AgentId, SupervisorError> {
        let asked = crate::launch_options::Requested::default();
        let p = sup
            .lock()
            .unwrap()
            .prepare_start(r, start_checkout(&r.checkout), &asked)?;
        let made = p.make_worktree();
        let prepared = sup.lock().unwrap().prepare_launch(p, made);
        let mut launch = prepared.map_err(crate::supervisor::start::FailedStart::undo)?;
        let spawned = launch.spawn();
        let put = sup
            .lock()
            .unwrap()
            .put_back(launch, spawned, Instant::now());
        put.map_err(crate::supervisor::start::FailedStart::undo)
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// t-6088 B2: an adapter agent's start runs its adapter's handshake (`initialize`, the session's start: 2 s here, `--slow-start`)
    /// with the supervisor's lock let go: every other command takes the lock at once meanwhile. The agent is in no list until its
    /// put-back, and a stop of it answers `not_found`; then it runs, rooted at its adapter.
    #[test]
    fn an_adapter_agents_start_holds_no_lock_through_its_handshake() {
        let (root, repo, mut sup) = rig("adapter-unlocked");
        let pid_file = root.join("adapter.pid");
        adapter_kind(
            &mut sup,
            "slow",
            &[
                "--slow-start".into(),
                format!("--pid-file={}", pid_file.display()),
            ],
        );
        let sup = Arc::new(Mutex::new(sup));
        let starting = {
            let (sup, r) = (Arc::clone(&sup), req(&repo, &root, "slow", "slow"));
            std::thread::spawn(move || {
                let at = Instant::now();
                (start_as_the_node_does(&sup, &r), at.elapsed())
            })
        };
        // The adapter writes its pid first thing; a start that ends before that (its worktree, its spawn) says why, not only that the
        // pid did not come in time.
        wait_for("the adapter never started", || {
            pid_file.exists() || starting.is_finished()
        });
        if !pid_file.exists() {
            let (started, took) = starting.join().unwrap();
            panic!("the start ended before its adapter wrote its pid, after {took:?}: {started:?}");
        }
        let pid: u32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let id = sup
            .lock()
            .unwrap()
            .starting()
            .pop()
            .expect("a starting agent");
        // Through the handshake: the lock is taken at once, the agent is in no list, a stop of it is not found.
        let mut longest = Duration::ZERO;
        let mut looked = 0;
        let mut named = None;
        while !starting.is_finished() {
            let at = Instant::now();
            let mut s = sup.lock().unwrap();
            longest = longest.max(at.elapsed());
            if s.still_starting(&id) {
                assert!(!s.list().iter().any(|v| v.id == id));
                assert!(matches!(s.stop(&id), Err(SupervisorError::NotFound(_))));
                // t-15569: not judged for good, and from the spawn on the starting adapter is named.
                match s.mesh_root(&id) {
                    MeshRoot::NotNow => {}
                    MeshRoot::Starting(p) => named = Some(p.pid),
                    other => panic!("{other:?}"),
                }
                looked += 1;
            }
            drop(s);
            std::thread::sleep(Duration::from_millis(20));
        }
        let (started, took) = starting.join().unwrap();
        assert_eq!(started.unwrap(), id);
        assert!(
            took >= Duration::from_millis(1500),
            "the start took {took:?}"
        );
        assert!(looked >= 10, "looked {looked} times during the handshake");
        assert!(
            longest < Duration::from_millis(500),
            "the lock was held {longest:?} during the handshake"
        );
        let mut s = sup.lock().unwrap();
        assert!(s.starting().is_empty());
        assert!(s.list().iter().any(|v| v.id == id && v.running));
        // t-6003 S3b-3c-3: the lists made through the handshake kept what its launch noted (its level, which each flow check of it
        // reads, and its account).
        let view = s.list().into_iter().find(|v| v.id == id).unwrap();
        assert!(
            view.confinement.is_some() && view.account.is_some(),
            "{view:?}"
        );
        assert!(matches!(s.mesh_root(&id), MeshRoot::Process(p) if p == pid));
        assert_eq!(named, Some(pid));
        s.stop(&id).unwrap();
        drop(s);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6088 B2: the node stops while an adapter agent's handshake runs without the lock. The stop waits for the handshake (a start
    /// spawning, at most `SPAWN_WAIT`); the start's put-back then finds the node stopped, and its adapter is ended and its worktree given
    /// back once the lock is let go.
    #[test]
    fn a_shutdown_during_an_adapters_handshake_ends_it_and_gives_its_worktree_back() {
        let (root, repo, mut sup) = rig("adapter-shutdown");
        let pid_file = root.join("adapter.pid");
        adapter_kind(
            &mut sup,
            "slow",
            &[
                "--slow-start".into(),
                format!("--pid-file={}", pid_file.display()),
            ],
        );
        let sup = Arc::new(Mutex::new(sup));
        let starting = {
            let (sup, r) = (Arc::clone(&sup), req(&repo, &root, "slow", "doomed"));
            std::thread::spawn(move || start_as_the_node_does(&sup, &r))
        };
        wait_for("the adapter never started", || pid_file.exists());
        let pid: u32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(agora_platform::process_exists(pid));
        sup.lock().unwrap().shutdown();
        let started = starting.join().unwrap();
        assert!(
            matches!(started, Err(SupervisorError::ShuttingDown(_))),
            "{started:?}"
        );
        // Ended off the start's thread (`discard_adapter`), soon after.
        wait_for("the adapter runs on after the node stopped", || {
            !agora_platform::process_exists(pid)
        });
        assert!(
            !root.join("wt/doomed").exists(),
            "the worktree was given back"
        );
        assert_eq!(git(&repo, &["branch", "--list", "agent/doomed"]).trim(), "");
        let s = sup.lock().unwrap();
        assert!(s.starting().is_empty());
        assert!(s.list().is_empty());
        assert_eq!(
            s.pending_starts.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        drop(s);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A slow adapter agent of `kind` started and stopped, to resume: its id and the file its next process writes its pid to.
    fn stopped_slow_adapter(
        sup: &mut Supervisor,
        root: &std::path::Path,
        repo: &std::path::Path,
    ) -> (AgentId, std::path::PathBuf) {
        let pid_file = root.join("adapter.pid");
        adapter_kind(
            sup,
            "slow",
            &[
                "--slow-start".into(),
                format!("--pid-file={}", pid_file.display()),
            ],
        );
        let id = sup
            .start(&req(repo, root, "slow", "again"), Instant::now())
            .unwrap();
        sup.stop(&id).unwrap();
        let _ = std::fs::remove_file(&pid_file);
        (id, pid_file)
    }

    fn pid_in(file: &std::path::Path) -> u32 {
        wait_for("the adapter never started", || file.exists());
        std::fs::read_to_string(file)
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    /// A resume's steps as `control::execute` runs them, each taking the lock only for itself.
    fn resume_as_the_node_does(
        sup: &Mutex<Supervisor>,
        id: &AgentId,
    ) -> Result<Vec<SupervisorEvent>, SupervisorError> {
        let prepared = sup.lock().unwrap().prepare_resume(id, None);
        let mut step = prepared?;
        let spawned = step.spawn();
        let put = sup
            .lock()
            .unwrap()
            .put_back_resume(*step, spawned, Instant::now());
        put.map_err(crate::supervisor::start::FailedStart::undo)
    }

    /// t-6088 B3, measured (`--ignored measure_the_supervisors_waits_while_agents_resume --nocapture`): 4 adapter agents whose session's
    /// start answers 2 s late (`--slow-start`) are resumed one after another while a probe takes the lock every 2 ms, by `resume_in`
    /// under the lock ("under", as before) or in steps ("without"). Interleaved twice.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_the_supervisors_waits_while_agents_resume() {
        for round in 0..2 {
            for without in [false, true] {
                let way = if without { "without" } else { "under" };
                let (root, repo, mut sup) = rig(&format!("measure-resume-{round}-{way}"));
                adapter_kind(&mut sup, "slow", &["--slow-start".into()]);
                sup.cfg.limits.max_agents = None;
                let ids: Vec<AgentId> = (0..4)
                    .map(|i| {
                        let id = sup
                            .start(&req(&repo, &root, "slow", &format!("r{i}")), Instant::now())
                            .unwrap();
                        sup.stop(&id).unwrap();
                        id
                    })
                    .collect();
                let sup = Arc::new(Mutex::new(sup));
                let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let probe = {
                    let (sup, stop) = (Arc::clone(&sup), Arc::clone(&stop));
                    std::thread::spawn(move || {
                        let mut waits = Vec::new();
                        while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                            let at = Instant::now();
                            drop(sup.lock().unwrap());
                            waits.push(at.elapsed());
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        waits
                    })
                };
                let mut held = Vec::new();
                for id in &ids {
                    if without {
                        let at = Instant::now();
                        let prepared = sup.lock().unwrap().prepare_resume(id, None);
                        let mut lock = at.elapsed();
                        let mut step = prepared.unwrap();
                        let spawned = step.spawn();
                        let mut guard = sup.lock().unwrap();
                        let at = Instant::now();
                        guard
                            .put_back_resume(*step, spawned, Instant::now())
                            .unwrap();
                        lock += at.elapsed();
                        held.push(lock);
                    } else {
                        let mut guard = sup.lock().unwrap();
                        let at = Instant::now();
                        guard.resume_in(id, Instant::now(), None).unwrap();
                        held.push(at.elapsed());
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                let mut waits = probe.join().unwrap();
                waits.sort();
                held.sort();
                eprintln!(
                    "t-6088 resumes: round {round} {way}: lock held per resume p50={:?} max={:?}; probe waits n={} p50={:?} p99={:?} max={:?}",
                    held[held.len() / 2],
                    held.last().copied().unwrap_or_default(),
                    waits.len(),
                    waits.get(waits.len() / 2).copied().unwrap_or_default(),
                    waits.get(waits.len() * 99 / 100).copied().unwrap_or_default(),
                    waits.last().copied().unwrap_or_default(),
                );
                let mut s = sup.lock().unwrap();
                for id in &ids {
                    let _ = s.stop(id);
                }
                drop(s);
                drop(sup);
                let _ = std::fs::remove_dir_all(&root);
            }
        }
    }

    /// t-6088 B3: a resume runs its adapter's handshake (2 s, `--slow-start`) with the lock let go: the lock is taken at once
    /// meanwhile, and a second resume of the same agent is refused (`StillRunning`): no second process on its session. Then it runs.
    #[test]
    fn a_resume_holds_no_lock_through_its_handshake_and_a_second_one_is_refused() {
        let (root, repo, mut sup) = rig("resume-unlocked");
        let (id, pid_file) = stopped_slow_adapter(&mut sup, &root, &repo);
        let sup = Arc::new(Mutex::new(sup));
        let resuming = {
            let (sup, id) = (Arc::clone(&sup), id.clone());
            std::thread::spawn(move || resume_as_the_node_does(&sup, &id))
        };
        let pid = pid_in(&pid_file);
        let (mut longest, mut looked) = (Duration::ZERO, 0);
        let mut named = None;
        while !resuming.is_finished() {
            let at = Instant::now();
            let mut s = sup.lock().unwrap();
            longest = longest.max(at.elapsed());
            if s.still_starting(&id) {
                assert!(matches!(
                    s.resume(&id, Instant::now()),
                    Err(SupervisorError::StillRunning(_))
                ));
                // t-15569: not judged for good, and from the spawn on the starting adapter is named.
                match s.mesh_root(&id) {
                    MeshRoot::NotNow => {}
                    MeshRoot::Starting(p) => named = Some(p.pid),
                    other => panic!("{other:?}"),
                }
                // A list meanwhile keeps the level and account the resume noted (t-6003 S3b-3c-3).
                let _ = s.list();
                looked += 1;
            }
            drop(s);
            std::thread::sleep(Duration::from_millis(20));
        }
        let events = resuming.join().unwrap().unwrap();
        assert!(events
            .iter()
            .any(|e| matches!(e, SupervisorEvent::Resumed { agent, .. } if *agent == id)));
        assert!(looked >= 10, "looked {looked} times during the handshake");
        assert!(
            longest < Duration::from_millis(500),
            "the lock was held {longest:?} during the handshake"
        );
        let mut s = sup.lock().unwrap();
        assert!(s.list().iter().any(|v| v.id == id && v.running));
        let view = s.list().into_iter().find(|v| v.id == id).unwrap();
        assert!(
            view.confinement.is_some() && view.account.is_some(),
            "{view:?}"
        );
        assert!(matches!(s.mesh_root(&id), MeshRoot::Process(p) if p == pid));
        assert_eq!(named, Some(pid));
        s.stop(&id).unwrap();
        drop(s);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6088 B3: a stop that did not wait for a resume's put-back (the node's stop waits, bounded; past the bound it goes ahead)
    /// cancels it: the agent is stopped, and the put-back ends the resume's new process instead of giving it to the agent.
    #[test]
    fn a_stop_that_does_not_wait_cancels_the_resume_and_its_process_is_ended() {
        let (root, repo, mut sup) = rig("resume-cancelled");
        let (id, pid_file) = stopped_slow_adapter(&mut sup, &root, &repo);
        let sup = Arc::new(Mutex::new(sup));
        let resuming = {
            let (sup, id) = (Arc::clone(&sup), id.clone());
            std::thread::spawn(move || resume_as_the_node_does(&sup, &id))
        };
        let pid = pid_in(&pid_file);
        wait_for("never starting", || sup.lock().unwrap().still_starting(&id));
        sup.lock().unwrap().stop(&id).unwrap();
        let resumed = resuming.join().unwrap();
        assert!(
            matches!(resumed, Err(SupervisorError::NotFound(_))),
            "{resumed:?}"
        );
        wait_for("the cancelled resume's adapter runs on", || {
            !agora_platform::process_exists(pid)
        });
        let s = sup.lock().unwrap();
        assert!(!s.still_starting(&id));
        assert!(!s.list().iter().any(|v| v.id == id && v.running));
        assert!(s.cancelled_starts.is_empty());
        drop(s);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6088 B3b: a slow adapter agent started, with the node's loop left to start its restarts; its restart planned now.
    fn restart_planned(
        name: &str,
    ) -> (
        std::path::PathBuf,
        AgentId,
        std::path::PathBuf,
        Supervisor,
        restart::RestartStep,
    ) {
        restart_planned_with_gate(name, false)
    }

    fn restart_planned_with_gate(
        name: &str,
        gated: bool,
    ) -> (
        std::path::PathBuf,
        AgentId,
        std::path::PathBuf,
        Supervisor,
        restart::RestartStep,
    ) {
        let (root, repo, mut sup) = rig(name);
        let pid_file = root.join("adapter.pid");
        let gate = root.join("session-ready");
        let wait = if gated {
            std::fs::write(&gate, "ready").unwrap();
            format!("--session-waits={}", gate.display())
        } else {
            "--slow-start".into()
        };
        adapter_kind(
            &mut sup,
            "slow",
            &[wait, format!("--pid-file={}", pid_file.display())],
        );
        let id = sup
            .start(&req(&repo, &root, "slow", "crashy"), Instant::now())
            .unwrap();
        let _ = std::fs::remove_file(&pid_file);
        if gated {
            std::fs::remove_file(&gate).unwrap();
        }
        sup.set_defer_restarts(true);
        let mut events = Vec::new();
        sup.restart_adapter(&id, Instant::now(), &mut events);
        let mut due = sup.take_restarts();
        assert_eq!(due.len(), 1, "the restart was left to the caller");
        // Listed, and not waiting to restart: the tick does not restart it again meanwhile.
        assert!(sup.still_starting(&id));
        assert!(sup.list().iter().any(|v| v.id == id));
        let mut events = sup.tick(Instant::now());
        assert!(sup.take_restarts().is_empty());
        events.clear();
        (root, id, pid_file, sup, due.pop().unwrap())
    }

    /// t-6088 B3b, measured (`--ignored measure_the_lock_held_by_a_restart --nocapture`): how long a restart of an adapter whose
    /// session's start answers 2 s late holds the lock, run in the tick ("under", as before) or left to the node's loop ("without": its
    /// plan in the tick, its put-back after). 4 restarts each, interleaved twice.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_the_lock_held_by_a_restart() {
        for round in 0..2 {
            for without in [false, true] {
                let way = if without { "without" } else { "under" };
                let (root, repo, mut sup) = rig(&format!("measure-restart-{round}-{way}"));
                adapter_kind(&mut sup, "slow", &["--slow-start".into()]);
                let id = sup
                    .start(&req(&repo, &root, "slow", "m"), Instant::now())
                    .unwrap();
                sup.set_defer_restarts(without);
                let mut held = Vec::new();
                for _ in 0..4 {
                    let mut events = Vec::new();
                    let at = Instant::now();
                    sup.restart_adapter(&id, Instant::now(), &mut events);
                    let mut lock = at.elapsed();
                    for mut step in sup.take_restarts() {
                        let spawned = step.spawn();
                        let at = Instant::now();
                        assert!(sup
                            .put_back_restart(step, spawned, Instant::now(), &mut events)
                            .is_none());
                        lock += at.elapsed();
                    }
                    held.push(lock);
                }
                held.sort();
                eprintln!(
                    "t-6088 restarts: round {round} {way}: lock held per restart p50={:?} max={:?}",
                    held[held.len() / 2],
                    held.last().copied().unwrap_or_default()
                );
                sup.stop(&id).unwrap();
                drop(sup);
                let _ = std::fs::remove_dir_all(&root);
            }
        }
    }

    /// t-6088 B3b: the adapter cannot finish its handshake until the test releases it. While it waits, the supervisor's lock is free
    /// and a resume is refused. Its put-back says it started, and it runs, rooted at its new adapter.
    #[test]
    fn a_restart_left_to_the_nodes_loop_holds_no_lock_through_its_handshake() {
        let (root, id, pid_file, sup, mut step) =
            restart_planned_with_gate("restart-unlocked", true);
        let gate = root.join("session-ready");
        let sup = Arc::new(Mutex::new(sup));
        let release = ReleaseFileOnDrop(gate);
        let restarting = std::thread::spawn(move || {
            let spawned = step.spawn();
            (step, spawned)
        });
        let pid = pid_in(&pid_file);
        assert!(
            !restarting.is_finished(),
            "the handshake passed its closed gate"
        );
        let unlocked = match sup.try_lock() {
            Ok(mut s) => {
                assert!(matches!(
                    s.resume(&id, Instant::now()),
                    Err(SupervisorError::StillRunning(_))
                ));
                true
            }
            Err(std::sync::TryLockError::WouldBlock) => false,
            Err(e) => panic!("the supervisor's lock is poisoned: {e}"),
        };
        // Let the process go and join even when the lock assertion will fail.
        drop(release);
        let (step, spawned) = restarting.join().unwrap();
        assert!(
            unlocked,
            "the supervisor's lock was held during the gated handshake"
        );
        let mut events = Vec::new();
        let mut s = sup.lock().unwrap();
        assert!(s
            .put_back_restart(step, spawned, Instant::now(), &mut events)
            .is_none());
        assert!(events
            .iter()
            .any(|e| matches!(e, SupervisorEvent::Started { agent } if *agent == id)));
        assert!(!s.still_starting(&id));
        assert!(s.list().iter().any(|v| v.id == id && v.running));
        assert!(matches!(s.mesh_root(&id), MeshRoot::Process(p) if p == pid));
        s.stop(&id).unwrap();
        drop(s);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6088 B3b: a stop that did not wait for a restart's put-back cancels it: the agent stays stopped, and the put-back hands the
    /// new process back to be ended.
    #[test]
    fn a_stop_that_does_not_wait_leaves_the_restarted_process_to_be_ended() {
        let (root, id, pid_file, sup, mut step) = restart_planned("restart-cancelled");
        let sup = Arc::new(Mutex::new(sup));
        let restarting = std::thread::spawn(move || {
            let spawned = step.spawn();
            (step, spawned)
        });
        let pid = pid_in(&pid_file);
        sup.lock().unwrap().stop(&id).unwrap();
        let (step, spawned) = restarting.join().unwrap();
        let mut events = Vec::new();
        let left = sup
            .lock()
            .unwrap()
            .put_back_restart(step, spawned, Instant::now(), &mut events);
        assert!(events.is_empty(), "{events:?}");
        left.expect("the new process, to end").end();
        wait_for("the cancelled restart's adapter runs on", || {
            !agora_platform::process_exists(pid)
        });
        let s = sup.lock().unwrap();
        assert!(!s.still_starting(&id));
        assert!(!s.list().iter().any(|v| v.id == id && v.running));
        assert!(s.cancelled_starts.is_empty());
        drop(s);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13901: two terminal agents of a kind that notes where it ran, both due to restart, in the folders `a` and `b`, with the node's
    /// loop left to start their restarts. A folder that has not answered yet costs an attempt, and a busy machine may take many: none is
    /// given up here.
    fn two_due_in_folders(name: &str) -> (PathBuf, Supervisor, [(AgentId, PathBuf); 2]) {
        let (root, _repo, mut sup) = rig(name);
        sup.cfg.limits.max_agents = None;
        sup.cfg.restart = RestartPolicy {
            max_restarts: 1000,
            max_delay: Duration::from_secs(1),
            ..RestartPolicy::default()
        };
        let launch = serde_json::to_string(&[
            "sh",
            "-c",
            &format!("pwd -P >> '{}'; exec sleep 60", root.join("ran").display()),
        ])
        .unwrap();
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"
            ))
            .unwrap(),
        );
        sup.set_defer_restarts(true);
        let two = ["a", "b"].map(|n| {
            let folder = agora_platform::canonicalize_plain(&root).unwrap().join(n);
            std::fs::create_dir_all(&folder).unwrap();
            let id = AgentId::new(format!("agent-{n}"));
            sup.restore(Restore {
                account: None,
                picked: false,
                id: id.clone(),
                kind: "k".into(),
                project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
                folder: folder.clone(),
                directory: true,
                branch: String::new(),
                session: None,
                carry_on: false,
                private_config: None,
                fork_of: None,
                moved: None,
            })
            .unwrap();
            sup.agents.get_mut(&id).unwrap().restart_at = Some(Instant::now());
            (id, folder)
        });
        (root, sup, two)
    }

    /// The restarts the ticks plan until `done` (or 20 s have passed: the caller then asserts what is missing), started and put back as
    /// the node's loop does it. Waits for the outcome, not for a time a busy machine may need for one start alone.
    fn loop_until(
        sup: &mut Supervisor,
        done: impl Fn(&Supervisor, &[SupervisorEvent]) -> bool,
    ) -> (Vec<SupervisorEvent>, Duration) {
        let mut restarting = Restarts::new();
        let (mut events, mut longest) = (Vec::new(), Duration::ZERO);
        let from = Instant::now();
        while !done(sup, &events) && from.elapsed() < Duration::from_secs(20) {
            let at = Instant::now();
            events.extend(sup.tick(at));
            longest = longest.max(at.elapsed());
            restarting.begin(sup.take_restarts());
            for (step, spawned) in restarting.take(Duration::from_millis(50)) {
                assert!(sup
                    .put_back_restart(step, spawned, Instant::now(), &mut events)
                    .is_none());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        (events, longest)
    }

    /// t-13901: an agent due to restart whose folder does not answer holds up neither the lock nor another agent's restart; the attempt
    /// counts as failed, and the agent starts again once the folder answers.
    #[test]
    fn a_folder_that_does_not_answer_holds_up_no_other_agents_restart() {
        static HANGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
        static LOOKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        use std::sync::atomic::Ordering::SeqCst;
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, mut sup, [(a, _), (b, _)]) = two_due_in_folders("t13901-hangs");
        sup.folder_opener = |p| {
            if p.ends_with("a") {
                LOOKS.fetch_add(1, SeqCst);
                while HANGS.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                // And its answer comes late, as on a busy machine: after the next attempt has asked for it.
                std::thread::sleep(Duration::from_millis(200));
            }
            held_again(None, p)
        };
        let failed = |events: &[SupervisorEvent]| {
            events
                .iter()
                .any(|e| matches!(e, SupervisorEvent::Restarting { agent, .. } if *agent == a))
        };
        let from = Instant::now();
        let (mut events, longest) = loop_until(&mut sup, |s, _| s.agents[&b].terminal.is_some());
        let took = from.elapsed();
        assert!(sup.agents[&b].terminal.is_some(), "the other restarted");
        assert!(sup.agents[&a].terminal.is_none());
        assert!(
            longest < Duration::from_secs(1),
            "a tick held the lock {longest:?}"
        );
        // The look is given a second; a start of the other that took longer than that says nothing about it.
        assert!(
            took >= Duration::from_secs(1) || !failed(&events),
            "it is given time first: {events:?}"
        );
        if !failed(&events) {
            events.extend(loop_until(&mut sup, |_, events| failed(events)).0);
        }
        assert!(failed(&events), "then the attempt failed: {events:?}");
        // The next attempt asks the look that still waits, not the drive once more.
        sup.agents.get_mut(&a).unwrap().restart_at = Some(Instant::now());
        sup.tick(Instant::now());
        assert_eq!(LOOKS.load(SeqCst), 1);
        HANGS.store(false, SeqCst);
        sup.agents.get_mut(&a).unwrap().restart_at = Some(Instant::now());
        let _ = loop_until(&mut sup, |s, _| s.agents[&a].terminal.is_some());
        assert!(sup.agents[&a].terminal.is_some(), "it answers: started");
        assert!(sup.folder_looks.is_empty());
        for id in [a, b] {
            sup.stop(&id).unwrap();
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13863: an agent that crashed is not started again in a folder that was made again as another project; once its own is back, it is.
    #[test]
    fn a_crashed_agent_is_not_started_in_another_projects_folder() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, mut sup, [(a, folder), (b, _)]) = two_due_in_folders("t13863");
        let project = sup.agents[&a].agent.project.to_string();
        assert_eq!(sup.places().look(&folder, &project), Place::Its);
        let kept = root.join("kept");
        std::fs::rename(&folder, &kept).unwrap();
        std::fs::create_dir(&folder).unwrap();
        let failed = |events: &[SupervisorEvent]| {
            events
                .iter()
                .any(|e| matches!(e, SupervisorEvent::Restarting { agent, .. } if *agent == a))
        };
        let _ = loop_until(&mut sup, |s, events| {
            s.agents[&b].terminal.is_some() && failed(events)
        });
        assert!(sup.agents[&b].terminal.is_some(), "the other restarted");
        assert!(sup.agents[&a].terminal.is_none());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        // A look that waits to be taken holds the folder, on Windows against its removal.
        sup.folder_looks.clear();
        let end = Instant::now() + Duration::from_secs(20);
        while std::fs::remove_dir(&folder).is_err() {
            assert!(Instant::now() < end, "the folder is held");
            std::thread::sleep(Duration::from_millis(50));
        }
        std::fs::rename(&kept, &folder).unwrap();
        let _ = loop_until(&mut sup, |s, _| s.agents[&a].terminal.is_some());
        assert!(sup.agents[&a].terminal.is_some(), "its own again: started");
        for id in [a, b] {
            sup.stop(&id).unwrap();
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13901 keeps F1020: a link swapped in for an agent's selected folder is never followed at a restart, whether it was there when the
    /// folder was looked at or came between the look and the start.
    #[cfg(unix)]
    #[test]
    fn a_link_swapped_in_for_the_folder_is_not_followed_by_a_restart_of_the_loop() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, mut sup, [(a, at_a), (b, at_b)]) = two_due_in_folders("t13901-link");
        let theirs = root.join("theirs");
        std::fs::create_dir_all(&theirs).unwrap();
        let swap = |at: &std::path::Path| {
            std::fs::rename(at, at.with_extension("was")).unwrap();
            std::os::unix::fs::symlink(&theirs, at).unwrap();
        };
        swap(&at_a);
        let mut events = Vec::new();
        let until = Instant::now() + Duration::from_secs(20);
        let mut planned = Vec::new();
        // The two folders are looked at each on a thread of its own: either answer may come first.
        let refused = |events: &[SupervisorEvent]| {
            events
                .iter()
                .any(|e| matches!(e, SupervisorEvent::Restarting { agent, .. } if *agent == a))
        };
        while (planned.is_empty() || !refused(&events)) && Instant::now() < until {
            events.extend(sup.tick(Instant::now()));
            planned.extend(sup.take_restarts());
        }
        assert_eq!(planned.len(), 1, "only the one whose folder is its own");
        assert!(refused(&events), "{events:?}");
        swap(&at_b);
        let mut step = planned.pop().unwrap();
        let spawned = step.spawn();
        assert!(
            matches!(spawned, Err(SupervisorError::FolderMoved)),
            "swapped after the look: refused at the start"
        );
        assert!(sup
            .put_back_restart(step, spawned, Instant::now(), &mut events)
            .is_none());
        for id in [&a, &b] {
            assert!(sup.agents[id].terminal.is_none());
        }
        assert!(!root.join("ran").exists(), "nothing ran anywhere");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13901: a restart that is just starting when the node's loop ends is waited for (shortly) and its process is ended before the loop
    /// is gone, as the program may end right after; one whose start panics is a failed attempt, not an agent that starts for ever.
    #[test]
    fn a_restart_begun_as_the_loop_ends_is_ended_and_a_panic_is_a_failed_start() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, mut sup, [(a, _), (b, _)]) = two_due_in_folders("t13901-ends");
        sup.agents.get_mut(&b).unwrap().restart_at = None;
        // Told once the process runs, before it is handed over.
        sup.set_spawn_hook(Arc::new(|| panic!("in the hook")));
        let failed = |events: &[SupervisorEvent]| {
            events
                .iter()
                .any(|e| matches!(e, SupervisorEvent::Restarting { agent, .. } if *agent == a))
        };
        let (events, _) = loop_until(&mut sup, |_, events| failed(events));
        assert!(failed(&events), "{events:?}");
        assert!(!sup.still_starting(&a));
        sup.agents.get_mut(&a).unwrap().restart_at = None;

        let pid_file = root.join("pid");
        let argv = [
            "sh".to_string(),
            "-c".into(),
            // Git's `sh` on Windows counts its processes by itself: `$$` there names some other process, or none. No `exec`: it would
            // give the program a new number.
            format!(
                "{{ cat /proc/$$/winpid 2>/dev/null || echo $$; }} > '{0}.new'; mv '{0}.new' '{0}'; sleep 60; :",
                pid_file.display()
            ),
        ];
        let at = pid_file.clone();
        sup.set_spawn_hook(Arc::new(move || {
            let _ = pid_in(&at);
            std::thread::sleep(Duration::from_millis(300));
        }));
        sup.kinds.get_mut("k").unwrap().manifest.process.launch = argv.to_vec();
        sup.agents.get_mut(&b).unwrap().restart_at = Some(Instant::now());
        let until = Instant::now() + Duration::from_secs(20);
        let mut planned = Vec::new();
        while planned.is_empty() && Instant::now() < until {
            sup.tick(Instant::now());
            planned = sup.take_restarts();
        }
        assert_eq!(planned.len(), 1);
        let mut restarting = Restarts::new();
        restarting.begin(planned);
        let pid = pid_in(&pid_file);
        assert!(agora_platform::process_exists(pid), "the restart's process");
        assert!(restarting.take(Duration::ZERO).is_empty(), "still starting");
        drop(restarting);
        assert!(!sup.still_starting(&b));
        wait_for("the restart's process runs on without a loop", || {
            !agora_platform::process_exists(pid)
        });
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-13901: a restart whose adapter answers late does not make the node's loop wait, and one that starts after the loop is over is
    /// ended: nobody puts it back.
    #[test]
    fn a_slow_restart_does_not_hold_the_loop_and_is_ended_with_it() {
        let (root, id, pid_file, sup, step) = restart_planned("restart-slow-loop");
        let mut restarting = Restarts::new();
        let from = Instant::now();
        restarting.begin(vec![step]);
        assert!(restarting.take(Duration::from_millis(50)).is_empty());
        assert!(restarting.take(Duration::ZERO).is_empty());
        assert!(
            from.elapsed() < Duration::from_millis(1500),
            "its handshake takes 2 s: {:?}",
            from.elapsed()
        );
        let pid = pid_in(&pid_file);
        drop(restarting);
        wait_for("the restart's adapter runs on without a loop", || {
            !agora_platform::process_exists(pid)
        });
        assert!(!sup.still_starting(&id));
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6088 B1b, measured (`--ignored measure_the_lock_held_by_a_folder_launch --nocapture`): how long an AgentLaunch of an adapter
    /// whose session's start answers 2 s late holds the lock in its folder, all of it under the lock ("under",
    /// `start_selected_with_options`, as before) or in steps ("without"). 4 launches each, interleaved twice.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_the_lock_held_by_a_folder_launch() {
        for round in 0..2 {
            for without in [false, true] {
                let way = if without { "without" } else { "under" };
                let (root, repo, mut sup) = rig(&format!("measure-launch-{round}-{way}"));
                adapter_kind(&mut sup, "slow", &["--slow-start".into()]);
                sup.cfg.limits.max_agents = None;
                let project = start_checkout(&repo).unwrap().project;
                let asked = crate::launch_options::Requested::default();
                let mut held = Vec::new();
                for i in 0..4 {
                    let r = req(&repo, &root, "slow", &format!("l{i}"));
                    let at = Instant::now();
                    if without {
                        let step = sup.prepare_selected(
                            &r,
                            project.clone(),
                            &repo,
                            false,
                            &asked,
                            Instant::now(),
                            None,
                        );
                        let mut lock = at.elapsed();
                        let Ok(DirectoryStep::Launch(mut launch)) = step else {
                            panic!("an adapter's launch");
                        };
                        let spawned = launch.spawn();
                        let at = Instant::now();
                        assert!(sup.put_back(launch, spawned, Instant::now()).is_ok());
                        lock += at.elapsed();
                        held.push(lock);
                    } else {
                        sup.start_selected_with_options(
                            &r,
                            project.clone(),
                            &repo,
                            false,
                            &asked,
                            Instant::now(),
                            None,
                        )
                        .unwrap();
                        held.push(at.elapsed());
                    }
                }
                held.sort();
                eprintln!(
                    "t-6088 launches: round {round} {way}: lock held per launch p50={:?} max={:?}",
                    held[held.len() / 2],
                    held.last().copied().unwrap_or_default()
                );
                drop(sup);
                let _ = std::fs::remove_dir_all(&root);
            }
        }
    }

    /// t-10623, measured (`--ignored measure_the_lock_held_by_a_terminal_folder_launch --nocapture`): how long a terminal agent's
    /// AgentLaunch (and a terminal helper, which takes the same `prepare_selected`) holds the supervisor's lock, in the folder and in a
    /// separate worktree of it, that worktree made under the lock (as before t-10623, `start_selected_with_options`) or without it, while
    /// a probe takes the lock every 2 ms. 40 launches of a `sh` agent each, 5 ms apart, twice.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_the_lock_held_by_a_terminal_folder_launch() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        fn percentile(sorted: &[Duration], p: f64) -> Duration {
            if sorted.is_empty() {
                return Duration::ZERO;
            }
            let at = ((sorted.len() - 1) as f64 * p).round() as usize;
            sorted[at.min(sorted.len() - 1)]
        }
        let end = Instant::now() + Duration::from_secs(4);
        while !agora_platform::own_scopes()
            && std::path::Path::new("/proc/self/cgroup").exists()
            && Instant::now() < end
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!(
            "t-10623 launches: own scopes {}",
            agora_platform::own_scopes()
        );
        let n = 40;
        for round in 0..2 {
            for (way, separate, split, record) in [
                ("in place", false, false, false),
                ("separate, worktree under the lock", true, false, false),
                ("separate, worktree without the lock", true, true, false),
                // t-10692: with the node's spawn record on disk, as a node runs (its `note` made in the spawn's hook, its write by the writer).
                ("in place, spawn record on disk", false, false, true),
                (
                    "separate, worktree without the lock, spawn record on disk",
                    true,
                    true,
                    true,
                ),
            ] {
                let (root, repo, mut sup) = rig(&format!(
                    "measure-tlaunch-{round}-{}{}{}",
                    u8::from(separate),
                    u8::from(split),
                    u8::from(record)
                ));
                shell(&mut sup);
                let noted = Arc::new(Mutex::new(Vec::<Duration>::new()));
                if record {
                    let data = root.join("data");
                    std::fs::create_dir_all(&data).unwrap();
                    let spawned = Arc::new(crate::spawn_record::SpawnRecord::open(&data));
                    let noted = Arc::clone(&noted);
                    sup.set_process_hook(Arc::new(move |id, pid, before_ms| {
                        let at = Instant::now();
                        if let Ok(p) = agora_platform::process_identity(pid) {
                            spawned.note(id, p, before_ms);
                        }
                        noted.lock().unwrap().push(at.elapsed());
                    }));
                }
                sup.cfg.limits.max_agents = None;
                let project = start_checkout(&repo).unwrap().project;
                let sup = Arc::new(Mutex::new(sup));
                let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let probe = {
                    let (sup, stop) = (Arc::clone(&sup), Arc::clone(&stop));
                    std::thread::spawn(move || {
                        let mut waits = Vec::new();
                        while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                            let at = Instant::now();
                            drop(sup.lock().unwrap());
                            waits.push(at.elapsed());
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        waits
                    })
                };
                let asked = crate::launch_options::Requested::default();
                let began = Instant::now();
                let (mut ids, mut held) = (Vec::new(), Vec::new());
                // t-10692: as the answer waits, the lock let go, for the start's row on disk.
                let mut answered = Vec::new();
                let answer = |answered: &mut Vec<Duration>| {
                    let at = Instant::now();
                    crate::spawn_record::flush_noted();
                    answered.push(at.elapsed());
                };
                for i in 0..n {
                    let r = req(&repo, &root, "shell", &format!("t{i}"));
                    if split {
                        // As AgentLaunch runs it: judged under the lock, the worktree made without it, then on under it again.
                        let mut guard = sup.lock().unwrap();
                        let at = Instant::now();
                        let step = guard.prepare_selected(
                            &r,
                            project.clone(),
                            &repo,
                            true,
                            &asked,
                            Instant::now(),
                            None,
                        );
                        let mut lock = at.elapsed();
                        drop(guard);
                        let Ok(DirectoryStep::Worktree(step)) = step else {
                            panic!("a separate worktree");
                        };
                        let made = step.make_worktree();
                        let mut guard = sup.lock().unwrap();
                        let at = Instant::now();
                        let Ok(DirectoryStep::Started(id)) =
                            guard.continue_selected(step, made, Instant::now())
                        else {
                            panic!("a terminal agent started");
                        };
                        lock += at.elapsed();
                        drop(guard);
                        held.push(lock);
                        answer(&mut answered);
                        ids.push(id);
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    let mut guard = sup.lock().unwrap();
                    let at = Instant::now();
                    let id = guard
                        .start_selected_with_options(
                            &r,
                            project.clone(),
                            &repo,
                            separate,
                            &asked,
                            Instant::now(),
                            None,
                        )
                        .unwrap();
                    held.push(at.elapsed());
                    drop(guard);
                    answer(&mut answered);
                    ids.push(id);
                    std::thread::sleep(Duration::from_millis(5));
                }
                let total = began.elapsed();
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                let mut waits = probe.join().unwrap();
                waits.sort();
                held.sort();
                eprintln!(
                    "t-10623 launches: {way} round {round}: lock held per launch p50={:?} p90={:?} max={:?}; {n} in {total:?}",
                    percentile(&held, 0.5),
                    percentile(&held, 0.9),
                    held.last().copied().unwrap_or_default(),
                );
                let mut noted = noted.lock().unwrap().clone();
                noted.sort();
                if !noted.is_empty() {
                    eprintln!(
                        "t-10623 launches: {way} round {round}: spawn record's hook p50={:?} p90={:?} max={:?}",
                        percentile(&noted, 0.5),
                        percentile(&noted, 0.9),
                        noted.last().copied().unwrap_or_default(),
                    );
                    answered.sort();
                    eprintln!(
                        "t-10623 launches: {way} round {round}: the answer's wait for the row, lock let go, p50={:?} p90={:?} max={:?}",
                        percentile(&answered, 0.5),
                        percentile(&answered, 0.9),
                        answered.last().copied().unwrap_or_default(),
                    );
                }
                eprintln!(
                    "t-10623 launches: {way} round {round}: probe waits n={} p50={:?} p90={:?} p99={:?} max={:?}",
                    waits.len(),
                    percentile(&waits, 0.5),
                    percentile(&waits, 0.9),
                    percentile(&waits, 0.99),
                    waits.last().copied().unwrap_or_default(),
                );
                {
                    let mut sup = sup.lock().unwrap();
                    for id in &ids {
                        let _ = sup.stop(id);
                    }
                }
                drop(sup);
                let _ = std::fs::remove_dir_all(&root);
            }
        }
    }

    /// t-6088 B1b: an adapter agent's AgentLaunch in a separate worktree, its launch refused at its put-back (the node began to stop
    /// while its 2 s handshake ran without the lock): its adapter is ended and the worktree made for it given back, once the lock is
    /// let go.
    #[test]
    fn a_launch_in_a_separate_worktree_refused_at_its_put_back_ends_its_adapter_and_gives_the_worktree_back(
    ) {
        let (root, repo, mut sup) = rig("selected-refused");
        let pid_file = root.join("adapter.pid");
        adapter_kind(
            &mut sup,
            "slow",
            &[
                "--slow-start".into(),
                format!("--pid-file={}", pid_file.display()),
            ],
        );
        let project = start_checkout(&repo).unwrap().project;
        let r = req(&repo, &root, "slow", "separate");
        let asked = crate::launch_options::Requested::default();
        let step = sup.prepare_selected(&r, project, &repo, true, &asked, Instant::now(), None);
        // t-10623: its worktree made without the lock first.
        let Ok(DirectoryStep::Worktree(step)) = step else {
            panic!("a separate worktree to make without the lock");
        };
        let made = step.make_worktree();
        let step = sup.continue_selected(step, made, Instant::now());
        let Ok(DirectoryStep::Launch(mut launch)) = step else {
            panic!("an adapter's launch to start without the lock");
        };
        assert!(root.join("wt/separate").is_dir(), "the worktree was made");
        let id = launch.id().clone();
        assert!(sup.still_starting(&id));
        let spawned = launch.spawn();
        let pid = pid_in(&pid_file);
        assert!(agora_platform::process_exists(pid));
        sup.shutdown();
        let failed = sup.put_back(launch, spawned, Instant::now()).unwrap_err();
        let error = failed.undo();
        assert!(
            matches!(error, SupervisorError::ShuttingDown(_)),
            "{error:?}"
        );
        wait_for("the refused launch's adapter runs on", || {
            !agora_platform::process_exists(pid)
        });
        assert!(
            !root.join("wt/separate").exists(),
            "the worktree was given back"
        );
        assert_eq!(
            git(&repo, &["branch", "--list", "agent/separate"]).trim(),
            ""
        );
        assert!(!sup.still_starting(&id));
        assert_eq!(
            sup.pending_starts.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-10623: an AgentLaunch in a separate worktree is judged under the lock and its worktree made without it: until it goes on
    /// (`continue_selected`) nothing is written, it keeps its place among the limits (`max_agents = 1`: another start is refused), and
    /// what it took for itself under the first lock (here a reused id, which the caller forgets at once, as AgentLaunch does) is the
    /// agent's when it goes on.
    #[test]
    fn a_separate_launch_makes_its_worktree_without_the_lock_and_keeps_what_it_took() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig("selected-worktree");
        shell(&mut sup);
        let project = start_checkout(&repo).unwrap().project;
        let asked = crate::launch_options::Requested::default();
        let reused = AgentId::new("agent-reused");
        sup.reuse_id_for_next_start(reused.clone());
        let one = req(&repo, &root, "shell", "apart");
        let step = sup.prepare_selected(
            &one,
            project.clone(),
            &repo,
            true,
            &asked,
            Instant::now(),
            None,
        );
        sup.forget_reused_id();
        let Ok(DirectoryStep::Worktree(step)) = step else {
            panic!("a separate worktree to make without the lock");
        };
        assert!(
            !root.join("wt/apart").exists(),
            "nothing written under the lock"
        );
        assert_eq!(
            sup.pending_starts.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        let other = req(&repo, &root, "shell", "other");
        assert!(matches!(
            sup.start_selected(&other, project, &repo, false, Instant::now()),
            Err(SupervisorError::ResourceLimit { .. })
        ));
        let made = step.make_worktree();
        assert!(root.join("wt/apart").is_dir(), "the worktree was made");
        let Ok(DirectoryStep::Started(id)) = sup.continue_selected(step, made, Instant::now())
        else {
            panic!("a terminal agent started");
        };
        assert_eq!(id, reused, "the id it took at its first step");
        let view = sup.list().into_iter().find(|v| v.id == id).unwrap();
        assert!(view.running);
        assert!(view.worktree.ends_with("wt/apart"), "{:?}", view.worktree);
        assert_eq!(
            sup.pending_starts.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        assert!(sup.reuse_id.is_none());
        sup.stop(&id).unwrap();
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-10623: a separate worktree's AgentLaunch refused when it goes on, for what changed while its worktree was made without the
    /// lock (the node began to stop, the checkout is being removed, the kind is gone), or by its caller before it goes on (a helper's
    /// asker ended): the worktree and its branch are given back, its place is let go, and what it took for itself reaches no other
    /// start.
    #[test]
    fn a_separate_launch_refused_after_its_worktree_was_made_gives_it_back() {
        refused_after_worktree("kind", |sup, _| {
            sup.kinds.remove("shell");
        });
        refused_after_worktree("shutdown", |sup, _| sup.shutdown());
        refused_after_worktree("removing", |sup, root| {
            let data = root.join("data");
            let w = crate::workspaces::Workspaces::open(&data, &root.join("wt")).unwrap();
            sup.set_workspaces(Arc::new(w));
            std::fs::write(data.join(crate::workspaces::DIR).join("x.claim"), "?").unwrap();
        });
        refused_after_worktree("caller", |_, _| {});
    }

    fn refused_after_worktree(
        name: &str,
        meanwhile: impl FnOnce(&mut Supervisor, &std::path::Path),
    ) {
        let (root, repo, mut sup) = rig(&format!("selected-refused-{name}"));
        shell(&mut sup);
        let project = start_checkout(&repo).unwrap().project;
        let asked = crate::launch_options::Requested::default();
        sup.reuse_id_for_next_start(AgentId::new("agent-reused"));
        sup.prompt_for_next_start(Some("hello".into()));
        let one = req(&repo, &root, "shell", "apart");
        let step = sup.prepare_selected(&one, project, &repo, true, &asked, Instant::now(), None);
        sup.forget_reused_id();
        sup.prompt_for_next_start(None);
        let Ok(DirectoryStep::Worktree(step)) = step else {
            panic!("{name}: a separate worktree to make without the lock");
        };
        let made = step.make_worktree();
        assert!(
            root.join("wt/apart").is_dir(),
            "{name}: the worktree was made"
        );
        meanwhile(&mut sup, &root);
        if name == "caller" {
            step.give_back(made.unwrap());
        } else {
            let error = sup.continue_selected(step, made, Instant::now()).err();
            assert!(
                matches!(
                    (name, &error),
                    ("kind", Some(SupervisorError::UnknownKind(_)))
                        | ("shutdown", Some(SupervisorError::ShuttingDown(_)))
                        | ("removing", Some(SupervisorError::FolderMoved))
                ),
                "{name}: {error:?}"
            );
        }
        assert!(
            !root.join("wt/apart").exists(),
            "{name}: the worktree was given back"
        );
        assert_eq!(
            git(&repo, &["branch", "--list", "agent/apart"]).trim(),
            "",
            "{name}"
        );
        assert!(sup.list().is_empty(), "{name}");
        assert_eq!(
            sup.pending_starts.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "{name}"
        );
        assert!(
            sup.reuse_id.is_none() && sup.next_prompt.is_none(),
            "{name}: taken by no other start"
        );
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn refused_at_put_back(name: &str, meanwhile: impl FnOnce(&mut Supervisor, &std::path::Path)) {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup) = rig(&format!("putback-{name}"));
        shell(&mut sup);
        let asked = crate::launch_options::Requested::default();
        let one = req(&repo, &root, "shell", "late");
        let Ok(p) = sup.prepare_start(&one, start_checkout(&repo), &asked) else {
            panic!("not a start with a worktree");
        };
        let made = p.make_worktree();
        let mut launch = sup.prepare_launch(p, made).unwrap();
        let id = launch.id().clone();
        let spawned = launch.spawn();
        let pid = spawned
            .as_ref()
            .map(crate::supervisor::start::Spawned::pid)
            .unwrap();
        assert!(agora_platform::process_exists(pid));
        meanwhile(&mut sup, &root);
        let failed = sup.put_back(launch, spawned, Instant::now()).unwrap_err();
        // Refused under the lock; ended (the process, then the worktree) once it is let go.
        assert!(
            agora_platform::process_exists(pid),
            "{name}: ended under the lock"
        );
        let error = failed.undo();
        assert!(
            matches!(
                (name, &error),
                ("kind", SupervisorError::UnknownKind(_))
                    | ("shutdown", SupervisorError::ShuttingDown(_))
                    | ("removing", SupervisorError::FolderMoved)
            ),
            "{name}: {error:?}"
        );
        assert!(
            !agora_platform::process_exists(pid),
            "{name}: the process runs on"
        );
        assert!(
            !root.join("wt/late").exists(),
            "the worktree was given back"
        );
        assert_eq!(git(&repo, &["branch", "--list", "agent/late"]).trim(), "");
        assert!(!sup.still_starting(&id));
        assert!(!sup.list().iter().any(|v| v.id == id));
        assert_eq!(
            sup.pending_starts.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        assert_eq!(sup.spawning.load(std::sync::atomic::Ordering::SeqCst), 0);
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6571 (t-6490's follow-up): an adapter whose output ends a while before its process ends with status 0, its restart budget
    /// spent, is finished, not given up on: the late status is read once more before giving up. Here a shell keeps the adapter's
    /// output until the fake adapter ended (`exit`, status 0), closes it, and ends with 0 300 ms later. Load margin: the extra look comes
    /// 1 s after the output ended (`LATE_STATUS_LOOK`), so a machine stalled for more than about 700 ms between the two could see it red.
    #[test]
    fn a_clean_end_whose_status_comes_late_is_finished_at_the_restart_budget() {
        if !cfg!(unix) {
            return;
        }
        let (root, repo, mut sup) = rig("late-clean-end");
        sup.cfg.restart.max_restarts = 0;
        let script = format!(
            "{:?} --adapter; exec 1>&-; sleep 0.3",
            crate::supervisor::fake_agent_bin::path()
        );
        sup.register(
            agora_adapters::Manifest::parse(&format!(
                "kind = \"late\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {}\n",
                serde_json::to_string(&["sh".to_string(), "-c".to_string(), script]).unwrap()
            ))
            .unwrap(),
        );
        let id = sup
            .start(&req(&repo, &root, "late", "late"), Instant::now())
            .unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        while sup
            .list()
            .iter()
            .any(|v| v.id == id && v.state != AgentState::Idle)
        {
            assert!(Instant::now() < until, "never idle");
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = sup.adapter_prompt(&id, "exit", false);
        let until = Instant::now() + Duration::from_secs(15);
        let mut ends = Vec::new();
        while !ends
            .iter()
            .any(|e| matches!(e, SupervisorEvent::Exited { .. }))
        {
            assert!(Instant::now() < until, "never ended");
            ends.extend(sup.tick(Instant::now()).into_iter().filter(|e| {
                matches!(
                    e,
                    SupervisorEvent::Exited { .. } | SupervisorEvent::GaveUp { .. }
                )
            }));
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !ends
                .iter()
                .any(|e| matches!(e, SupervisorEvent::GaveUp { .. })),
            "given up on: {ends:?}"
        );
        assert!(
            ends.iter().any(|e| matches!(e, SupervisorEvent::Exited { agent, status } if *agent == id && status.success())),
            "{ends:?}"
        );
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6430 (agent-224's check): an adapter agent that ended by itself with status 0 leaves nothing behind: no restart pending, no
    /// launch Git file, no process handle, not running (the restart's re-read finishes through the same `finish_adapter`).
    #[test]
    fn a_clean_adapter_end_leaves_nothing_behind() {
        let (root, repo, mut sup) = rig("clean-end");
        sup.cfg.restart.max_restarts = 3;
        adapter_kind(&mut sup, "fa", &[]);
        let id = sup
            .start(&req(&repo, &root, "fa", "clean"), Instant::now())
            .unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        while sup
            .list()
            .iter()
            .any(|v| v.id == id && v.state != AgentState::Idle)
        {
            assert!(Instant::now() < until, "never idle");
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = sup.adapter_prompt(&id, "exit", false);
        let until = Instant::now() + Duration::from_secs(15);
        let mut ended = false;
        while !ended {
            assert!(Instant::now() < until, "never ended");
            ended = sup.tick(Instant::now()).iter().any(
                |e| matches!(e, SupervisorEvent::Exited { agent, status } if *agent == id && status.success()),
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let e = sup.adapters.get(&id).unwrap();
        assert!(
            !e.running && e.restart_at.is_none() && e.git_config.is_none() && e.adapter.is_none()
        );
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-6465 (the narrower case): a resume's new process whose stop went ahead of its put-back (the stop is recorded, the resume
    /// cancelled), and the node killed before the put-back ended it: the spawn's record names it, so the next start ends it (its stop
    /// was asked for). Before the record, it ran on with the agent recorded as ended.
    #[test]
    fn a_resumes_process_a_stop_went_ahead_of_is_ended_at_the_next_start() {
        use agora_protocol::v1;
        if !agora_platform::PTY_SUPPORTED
            || agora_platform::process_identity(std::process::id()).is_err()
        {
            return;
        }
        let (root, repo, mut sup) = rig("spawn-record");
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
            )
            .unwrap(),
        );
        let record = Arc::new(crate::spawn_record::SpawnRecord::in_memory());
        let r = Arc::clone(&record);
        sup.set_process_hook(Arc::new(move |id, pid, before_ms| {
            if let Ok(p) = agora_platform::process_identity(pid) {
                r.note(id, p, before_ms);
            }
        }));
        let id = sup
            .start(&req(&repo, &root, "shell", "s"), Instant::now())
            .unwrap();
        assert_eq!(
            record.take_all().len(),
            1,
            "the start's process was written down"
        );
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let ledger = crate::ledger::Ledger::open(&data, 1).unwrap();
        ledger.observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: id.as_str().into(),
                project_id: "p".into(),
                worktree_id: "/wt/s".into(),
                kind: "shell".into(),
                run_id: vec![1; 16],
                ..Default::default()
            }),
            1,
        );
        sup.stop(&id).unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while sup.still_ending(&id) {
            assert!(Instant::now() < until, "the stop never ended");
            let _ = sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut step = sup.prepare_resume(&id, None).unwrap();
        let spawned = step.spawn();
        let rows = record.take_all();
        assert_eq!(rows.len(), 1);
        let process = rows[0].process.clone();
        for r in rows {
            record.note(&AgentId::new(r.agent), r.process, r.before_ms);
        }
        // The stop goes ahead of the put-back, and the node records it.
        sup.stop(&id).unwrap();
        ledger.observe(
            &v1::event::Body::AgentExited(v1::AgentExited {
                agent_id: id.as_str().into(),
                exit_code: crate::ledger::STOPPED_ON_REQUEST,
                ..Default::default()
            }),
            2,
        );
        // The node is killed before the put-back: the next start finds the new process running, its agent ended.
        // Written down as it was spawned (still the scope's helper where agents run in one): the same process as long as its pid,
        // start time and boot are.
        let runs = || {
            agora_platform::process_identity(process.pid)
                .is_ok_and(|now| crate::spawn_record::same_process(&process, &now))
        };
        assert!(runs());
        drop(ledger);
        let ledger = crate::ledger::Ledger::open(&data, 3).unwrap();
        let (done, _) = crate::spawn_record::reconcile(
            record.take_all(),
            &ledger,
            &[],
            agora_platform::process_identity,
            agora_platform::kill_process_if_same,
            4,
        );
        assert_eq!(
            done,
            [(
                id.as_str().to_string(),
                crate::spawn_record::Reconciled::EndedStopped
            )]
        );
        wait_for("the resume's process to end", || !runs());
        // (In-process the put-back still comes: it finds the resume cancelled.)
        let _ = sup.put_back_resume(*step, spawned, Instant::now());
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod flow_check_confinement_tests {
    use super::*;
    use crate::sandbox::{Level, SandboxPolicy};
    use crate::supervisor::CheckConfinement;

    /// ADR-0169 decision 4 (t-6004 S4b-2): a flow's check follows the agent's own recorded launch, never the node's setting now, and
    /// an unknown or changed one is refused rather than guessed.
    #[test]
    fn a_flow_check_gets_the_agents_own_launch_or_nothing() {
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(
                "kind = \"acp\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = { argv = [\"opencode\", \"acp\"] }\n",
            )
            .unwrap(),
        );
        // Beside the test's own binary (the build's profile folder), never under the temp folder: a confined profile may write and
        // read `/tmp`, so a file there is no file beside the agent's folder that the check must not read (agent-42's run on gmktec).
        let base = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.parent()?.to_path_buf()))
            .expect("the test binary's folder");
        let root = base.join(format!("agora-flow-conf-{}", std::process::id()));
        assert!(
            !root.starts_with("/tmp") && !root.starts_with(std::env::temp_dir()),
            "the check's folder must be outside the temp folder: {}",
            root.display()
        );
        let worktree = root.join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        let id = AgentId::new("agent-1");
        let check = |sup: &Supervisor| sup.check_confinement(&id, "p", "acp", &worktree, None);
        // Nothing recorded for this launch (a run taken up from the holder): refused, even on a node that does not confine.
        assert!(matches!(check(&sup), CheckConfinement::Refused));
        // Launched unconfined under a node that does not confine: its check is not confined either.
        sup.note_level(&id, Level::Off);
        assert!(matches!(check(&sup), CheckConfinement::Unconfined));
        // Launched unconfined, but the owner confines agents now: refused, never wider than the node's setting now (agent-224).
        sup.set_sandbox(SandboxPolicy {
            level: Level::Worktree,
            ..Default::default()
        });
        assert!(matches!(check(&sup), CheckConfinement::Refused));
        // Launched confined, the node confining the same way: the kind's profile in that checkout, its folder writable.
        sup.note_level(&id, Level::Worktree);
        let CheckConfinement::Confined(profile, _file) = check(&sup) else {
            panic!("a confined check");
        };
        assert!(
            profile.write.iter().any(|w| w == &worktree),
            "{:?}",
            profile.write
        );
        assert!(!profile.offline);
        // Amendment E: what this node noted at its own launch goes before the ledger, whatever that says.
        assert!(matches!(
            sup.check_confinement(&id, "p", "acp", &worktree, Some(([1; 16], "off".into()))),
            CheckConfinement::Confined(..)
        ));
        // That profile holds the check: it cannot read a file beside the agent's folder (agent-224's review of the plan).
        let secret = root.join("secret.txt");
        std::fs::write(&secret, "the-words-outside").unwrap();
        let line = format!(
            "cat '{}'; echo inside > '{}'",
            secret.display(),
            worktree.join("in").display()
        );
        let ended = crate::flow_checks::run(
            &crate::flow_checks::Check {
                argv: vec!["sh".into(), "-c".into(), line],
                dir: ".".into(),
                timeout: std::time::Duration::from_secs(30),
                env: Vec::new(),
                metric: None,
            },
            &crate::flow_checks::Place {
                checkout: &worktree,
                sandbox: Some(&profile),
                path: std::env::var_os("PATH"),
                home: std::env::var_os("HOME"),
            },
            &|t: &str| t.to_string(),
            &std::sync::atomic::AtomicBool::new(false),
        );
        if cfg!(windows) || !agora_platform::sandbox_supported() {
            assert_eq!(
                ended,
                crate::flow_checks::Ended::Refused(crate::flow_checks::Refused::Confinement)
            );
        } else {
            let crate::flow_checks::Ended::Ran(o) = ended else {
                panic!("the check ran: {ended:?}");
            };
            assert!(!o.tail.contains("the-words-outside"), "{:?}", o.tail);
            assert!(
                worktree.join("in").exists(),
                "its own folder is writable: {:?}",
                o.tail
            );
        }
        // The owner changed the level since the launch, either way: refused, never the new level in its place.
        for now in [Level::Off, Level::WorktreeOffline] {
            sup.set_sandbox(SandboxPolicy {
                level: now,
                ..Default::default()
            });
            assert!(matches!(check(&sup), CheckConfinement::Refused), "{now:?}");
        }
        // An unknown kind: refused.
        assert!(matches!(
            sup.check_confinement(&id, "p", "nope", &worktree, None),
            CheckConfinement::Refused
        ));
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod self_update_kind_tests {
    use super::*;

    /// ADR-0166 Amendment A: the kinds list says which kinds this node would update and check, from their manifests alone, as the
    /// plan decides; never for a kind from the ACP registry.
    /// ADR-0199: the kinds list carries each manifest's `[paste]`: how the kind takes an image, and the prefix typed before a path; a kind
    /// that says nothing lists empty.
    #[test]
    fn the_kinds_list_says_how_each_kind_takes_an_image() {
        let manifest = |kind: &str, paste: &str| {
            agora_adapters::Manifest::parse(&format!(
                "kind = \"{kind}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {}\n[process]\nlaunch = [\"{kind}\"]\n{paste}",
                agora_adapters::manifest::ENGINE_VERSION
            ))
            .unwrap()
        };
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(manifest("silent", ""));
        sup.register(manifest(
            "pathy",
            "[paste]\nimage = \"path\"\nimage_prefix = \"@\"\n",
        ));
        sup.register(manifest("chatty", "[paste]\nimage = \"acp\"\n"));
        sup.register(manifest("blind", "[paste]\nimage = \"none\"\n"));
        let kinds = sup.kinds();
        let says = |k: &str| {
            kinds
                .iter()
                .find(|x| x.kind == k)
                .map(|x| (x.paste_image.as_str(), x.paste_image_prefix.as_str()))
        };
        assert_eq!(says("silent"), Some(("", "")));
        assert_eq!(says("pathy"), Some(("path", "@")));
        assert_eq!(says("chatty"), Some(("acp", "")));
        assert_eq!(says("blind"), Some(("none", "")));
    }

    /// ADR-0199: a kind that says nothing takes `acp` when it launches structured (an ACP agent, or one from the ACP registry), and
    /// nothing (read as `none`) when it is a terminal kind; an explicit word always wins, `none` included.
    #[test]
    fn a_kind_without_paste_takes_acp_only_when_it_launches_structured() {
        let manifest = |kind: &str, rest: &str| {
            agora_adapters::Manifest::parse(&format!(
                "kind = \"{kind}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {}\n[process]\nlaunch = [\"{kind}\"]\n{rest}",
                agora_adapters::manifest::ENGINE_VERSION
            ))
            .unwrap()
        };
        let acp = "[structured]\nacp = { argv = [\"opencode\", \"acp\"] }\n";
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(manifest("tui", ""));
        sup.register(manifest("structured", acp));
        sup.register_from_registry(manifest("registry", acp));
        sup.register(manifest(
            "structured-none",
            &format!("{acp}[paste]\nimage = \"none\"\n"),
        ));
        let kinds = sup.kinds();
        let says = |k: &str| {
            kinds
                .iter()
                .find(|x| x.kind == k)
                .map(|x| x.paste_image.as_str())
        };
        assert_eq!(says("tui"), Some(""));
        assert_eq!(says("structured"), Some("acp"));
        // A registry kind the policy lists is `acp` too (one it withholds is not listed at all).
        assert!(matches!(says("registry"), None | Some("acp")));
        assert_eq!(says("structured-none"), Some("none"));
    }

    #[test]
    fn the_kinds_list_says_which_kinds_update_themselves_and_which_can_check() {
        let manifest = |kind: &str, update: &str| {
            agora_adapters::Manifest::parse(&format!(
                "kind = \"{kind}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {}\n[process]\nlaunch = [\"{kind}\"]\n{update}",
                agora_adapters::manifest::ENGINE_VERSION
            ))
            .unwrap()
        };
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(manifest("plain", ""));
        sup.register(manifest(
            "upd",
            "[update]\ncommand = [\"upd\", \"update\"]\n",
        ));
        sup.register(manifest(
            "chk",
            "[update]\ncommand = [\"chk\", \"update\"]\ncheck = [\"chk\", \"update\", \"--check\"]\n",
        ));
        sup.register_from_registry(manifest(
            "reg",
            "[update]\ncommand = [\"reg\", \"update\"]\ncheck = [\"reg\", \"check\"]\n",
        ));
        let kinds = sup.kinds();
        let says = |k: &str| {
            kinds
                .iter()
                .find(|x| x.kind == k)
                .map(|x| (x.self_update, x.update_check))
        };
        assert_eq!(says("plain"), Some((false, false)));
        assert_eq!(says("upd"), Some((true, false)));
        assert_eq!(says("chk"), Some((true, true)));
        // A registry kind the policy lists says neither; one it withholds is not listed at all.
        assert!(matches!(says("reg"), None | Some((false, false))));
        // The plan's view agrees: a kind it would update has one, one it would not has none.
        assert!(sup.self_update_view("upd").is_some());
        assert!(sup.self_update_view("plain").is_none());
        assert!(sup.self_update_view("reg").is_none());
    }
}

/// ADR-0190 slice 2 (t-10434): the launch of a kind with `[host]`.
#[cfg(unix)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod host_launch_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A program that answers the probe (`--version --json`) with `probe_json` and otherwise writes its arguments and environment to
    /// `out` (moved into place whole) and waits.
    fn tool(root: &std::path::Path, probe_json: &str) -> std::path::PathBuf {
        let path = root.join("host-tool.sh");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo '{probe_json}'; exit 0; fi\n{{ echo \"ARGS $*\"; env; }} > '{out}.tmp'; mv '{out}.tmp' '{out}'; sleep 60\n",
            out = root.join("out").display()
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn rig(
        name: &str,
        probe_json: &str,
    ) -> (
        std::path::PathBuf,
        std::path::PathBuf,
        Supervisor,
        std::path::PathBuf,
    ) {
        rig_with(name, probe_json, "")
    }

    /// [`rig`] with `extra` added to the kind's manifest (another section).
    fn rig_with(
        name: &str,
        probe_json: &str,
        extra: &str,
    ) -> (
        std::path::PathBuf,
        std::path::PathBuf,
        Supervisor,
        std::path::PathBuf,
    ) {
        rig_full(name, probe_json, "", extra)
    }

    /// [`rig_with`], with `top` (keys of the manifest's top level) before its tables.
    fn rig_full(
        name: &str,
        probe_json: &str,
        top: &str,
        extra: &str,
    ) -> (
        std::path::PathBuf,
        std::path::PathBuf,
        Supervisor,
        std::path::PathBuf,
    ) {
        let root =
            std::env::temp_dir().join(format!("agora-host-launch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@example.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@example.com")
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "init"]);
        let program = tool(&root, probe_json);
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits {
                max_agents: Some(1),
            },
        });
        sup.set_launch_hook(Box::new(|launch| {
            Some(agora_adapters::inject::Endpoint {
                command: launch.worktree.join("agora"),
                socket: launch.worktree.join("mesh.sock"),
            })
        }));
        let kind = Manifest::parse(&format!(
            "kind = \"hosty\"\ndisplay_name = \"Hosty\"\nversion = \"1\"\nmin_engine = {}\n{top}[process]\nlaunch = [\"{}\"]\n[host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\nversion_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n{extra}",
            agora_adapters::manifest::ENGINE_VERSION,
            program.display()
        ))
        .unwrap();
        sup.register(kind);
        (root, repo, sup, program)
    }

    fn start_request(repo: &std::path::Path, root: &std::path::Path) -> StartRequest {
        StartRequest {
            kind: "hosty".into(),
            checkout: repo.to_path_buf(),
            worktree_root: root.join("wt"),
            name: "one".into(),
            base: None,
        }
    }

    /// What the started tool wrote: `ARGS ...` then its environment.
    fn wrote(root: &std::path::Path) -> String {
        let out = root.join("out");
        let end = Instant::now() + std::time::Duration::from_secs(20);
        loop {
            if let Ok(t) = std::fs::read_to_string(&out) {
                return t;
            }
            assert!(Instant::now() < end, "the tool never wrote its environment");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn var<'a>(text: &'a str, name: &str) -> Option<&'a str> {
        text.lines()
            .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix('=')))
    }

    const HOST: &str = r#"{"hostProtocol":{"version":1,"agoraVersions":[1,2]}}"#;

    #[test]
    fn a_tool_that_speaks_the_protocol_is_started_with_the_flag_and_the_four_variables() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, program) = rig("host", HOST);
        sup.browser = Some(agora_platform::BrowserLauncher::install(&root, &program).unwrap());
        let spec = sup
            .kinds
            .get("hosty")
            .unwrap()
            .manifest
            .host
            .clone()
            .unwrap();
        // The probe has answered (it is warmed on a thread of its own in the node).
        assert!(matches!(
            sup.host_probes.choice(&program, &spec),
            crate::host_probe::Choice::Host { protocol: 2, .. }
        ));
        let a = sup
            .start(&start_request(&repo, &root), Instant::now())
            .unwrap();
        let text = wrote(&root);
        assert!(
            text.starts_with("ARGS --from-agora"),
            "{}",
            text.lines().next().unwrap_or("")
        );
        assert_eq!(var(&text, "AGORA_HOST_PROTOCOL"), Some("2"));
        let own = agora_platform::own_program().unwrap();
        assert_eq!(var(&text, "AGORA_AGENT_BIN"), Some(own.to_str().unwrap()));
        let socket = sup
            .report_token(&a)
            .map(|_| ())
            .and(var(&text, "AGORA_AGENT_SOCKET"));
        assert!(
            socket.is_some_and(|s| s.ends_with("mesh.sock")),
            "{socket:?}"
        );
        let open = var(&text, crate::supervisor::OPEN_URL_TOKEN_ENV).unwrap();
        let full = var(&text, "AGORA_REPORT_TOKEN").unwrap();
        assert!(open != full);
        assert_eq!(sup.open_url_token(&a, open), Ok(()));
        assert_eq!(sup.open_url_token(&a, full), Ok(()));
        assert!(sup.stand_facts(&a, Some((open, None)), "Stop").is_err());
        let report = crate::supervisor::HookReport {
            token: open,
            state: "idle",
            seq: 1,
            session: None,
        };
        assert!(sup.report_hook(&a, &report, Instant::now()).is_err());
        // The token the tool holds is this process's own, the one the report socket checks.
        assert_eq!(
            var(&text, "AGORA_REPORT_TOKEN").map(str::to_string),
            sup.report_token(&a)
        );
        assert_eq!(sup.host_protocol(&a), Some(2));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0190 decision 3 (slice 4): a run started in host mode is told through its host; the same kind's run that is not in host mode
    /// while its program is a host (one taken up from the holder after a node restart) is not told at all: never typed into.
    #[test]
    fn a_host_run_is_told_through_its_host_and_a_taken_up_one_not_at_all() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let mcp = "[mcp]\nmethod = \"config_file\"\npath = \".mcp.json\"\nformat = \"json\"\n";
        let (root, repo, mut sup, program) = rig_with("route", HOST, mcp);
        let spec = sup
            .kinds
            .get("hosty")
            .unwrap()
            .manifest
            .host
            .clone()
            .unwrap();
        assert!(matches!(
            sup.host_probes.choice(&program, &spec),
            crate::host_probe::Choice::Host { .. }
        ));
        let a = sup
            .start(&start_request(&repo, &root), Instant::now())
            .unwrap();
        wrote(&root);
        assert_eq!(
            sup.notice_route(&a).map(|(route, _)| route),
            Some(crate::mesh_notice::Route::Host)
        );
        let runs = sup.host_runs();
        assert_eq!(runs.len(), 1);
        assert_eq!((&runs[0].0, runs[0].2), (&a, 2));
        let told = |sup: &Supervisor| sup.list().iter().any(|v| v.id == a && v.host_restarted);
        assert!(!told(&sup));
        // As a node restart leaves a run it takes up from the holder (`adopt_held`): the mode is not known any more.
        let entry = sup.agents.get_mut(&a).unwrap();
        let terminal = entry.terminal.take().unwrap();
        entry.terminal = Some(terminal.with_host_protocol(None).into_taken_up());
        assert_eq!(sup.host_protocol(&a), None);
        assert_eq!(sup.notice_route(&a), None);
        assert!(told(&sup), "t-12464: its view says why");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0190 Amendment D decision 3: a taken-up run of a `[host]` kind is in host mode only with both its token and a version this node
    /// speaks with the kind; with one missing it keeps neither. A kind that is no host never gets a version.
    #[test]
    fn a_taken_up_host_run_keeps_its_mode_and_token_together_or_neither() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, _repo, sup, _program) = rig("upmode", HOST);
        let t = || Some("aa".repeat(32));
        assert_eq!(sup.taken_up_mode("hosty", t(), Some(2)), (t(), Some(2)));
        for (token, host) in [
            (t(), None),
            (None, Some(2)),
            (t(), Some(0)),
            // Above what this node speaks with a kind that does not turn answers on.
            (t(), Some(3)),
        ] {
            assert_eq!(sup.taken_up_mode("hosty", token, host), (None, None));
        }
        assert_eq!(sup.taken_up_mode("no-such-kind", t(), Some(2)).1, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The screen rules a kind needs for the typed wake, and its `[mcp]` (for [`rig_full`]).
    const TYPED_TOP: &str = "input_box = '^>[^\\S\\n]*((?s:.*))$'\n";
    const TYPED_TABLES: &str = "[mcp]\nmethod = \"config_file\"\npath = \".mcp.json\"\nformat = \"json\"\n\
        [[rules]]\nid = \"idle\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>'\n\
        [[ready]]\nid = \"empty\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>[^\\S\\n]*$'\n\
        [[typed]]\nid = \"typed\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^> \\S'\n";

    /// agent-249's S4 read, must-fix 1: the route follows how the run was started, never the probe's answer now. A run started as the
    /// screen kinds are (an older program, or before the probe answered) stays typed into when the program later answers as a host;
    /// a taken-up run of a `[host]` kind is never typed into, even with no answer kept at all (after a node restart).
    #[test]
    fn a_runs_route_follows_its_launch_not_the_probes_answer_now() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, program) = rig_full(
            "launchmode",
            r#"{"version":"1.0"}"#,
            TYPED_TOP,
            TYPED_TABLES,
        );
        let spec = sup
            .kinds
            .get("hosty")
            .unwrap()
            .manifest
            .host
            .clone()
            .unwrap();
        assert!(matches!(
            sup.host_probes.choice(&program, &spec),
            crate::host_probe::Choice::Screen { .. }
        ));
        let a = sup
            .start(&start_request(&repo, &root), Instant::now())
            .unwrap();
        wrote(&root);
        assert_eq!(sup.host_protocol(&a), None);
        let typed = Some(crate::mesh_notice::Route::Terminal);
        assert_eq!(sup.notice_route(&a).map(|(route, _)| route), typed);
        // ADR-0190 Amendment D: the ledger is given no mode for it, so a take-up never makes it a host run.
        assert_eq!(sup.host_runs(), []);
        // The program is upgraded to a host version while the run goes on: the probe says so now.
        let _ = std::fs::remove_file(&program);
        tool(&root, HOST);
        assert!(matches!(
            sup.host_probes.choice(&program, &spec),
            crate::host_probe::Choice::Host { .. }
        ));
        assert_eq!(
            sup.notice_route(&a).map(|(route, _)| route),
            typed,
            "a run keeps the mode it was launched in"
        );
        // Taken up from the holder after a node restart, with no probe answer kept: never typed into.
        let entry = sup.agents.get_mut(&a).unwrap();
        let terminal = entry.terminal.take().unwrap();
        entry.terminal = Some(terminal.into_taken_up());
        sup.host_probes = std::sync::Arc::default();
        assert_eq!(sup.notice_route(&a), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ADR-0197 (t-11275): a job of an agent gets, by provenance, only the kind's own variables on top of the node's environment;
    /// whatever the node set for the agent's run (here the open-url pair and the browser it names) is taken out, inherited or not.
    /// For shell variable names inherited from this process, every name a job gets, its agent got too.
    #[test]
    fn a_jobs_environment_is_the_kinds_own_and_never_more_than_its_agents() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, program) = rig_with(
            "jobenv",
            r#"{"version":"1.0"}"#,
            "[process.env]\nKIND_VAR = \"from-manifest\"\n",
        );
        sup.browser = Some(agora_platform::BrowserLauncher::install(&root, &program).unwrap());
        let a = sup
            .start(&start_request(&repo, &root), Instant::now())
            .unwrap();
        let text = wrote(&root);
        assert_eq!(var(&text, "KIND_VAR"), Some("from-manifest"));
        let recipe = sup.job_env(&a).unwrap();
        // The kind's own variable, and of what the launch set only PATH and HOME, with the agent's own values.
        assert!(recipe
            .add
            .contains(&("KIND_VAR".to_string(), "from-manifest".to_string())));
        for (k, v) in &recipe.add {
            assert!(
                k == "KIND_VAR"
                    || ((k == "PATH" || k == "HOME") && var(&text, k) == Some(v.as_str())),
                "{k} added"
            );
        }
        for name in [
            crate::supervisor::OPEN_URL_SOCKET_ENV,
            crate::supervisor::OPEN_URL_TOKEN_ENV,
            "BROWSER",
        ] {
            assert!(var(&text, name).is_some(), "the agent got {name}");
            assert!(recipe.remove.iter().any(|r| r == name), "{name}");
        }
        let agent: std::collections::BTreeSet<&str> = text
            .lines()
            .skip(1)
            .filter_map(|l| l.split_once('=').map(|(k, _)| k))
            .collect();
        // The probe runs env through /bin/sh, which can discard names such as BASH_FUNC_one%%
        // before env sees them. Give the recipe only inputs the probe can report. Check every output.
        let inherited = std::env::vars_os().filter(|(k, _)| {
            k.to_str().is_some_and(|name| {
                !name.is_empty()
                    && name.bytes().enumerate().all(|(i, b)| {
                        b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit())
                    })
            })
        });
        let job = recipe.compose(inherited);
        for (k, _) in &job {
            assert!(
                agent.contains(k.as_str()),
                "a job never gets {k}, which its agent did not"
            );
        }
        assert!(job
            .iter()
            .any(|(k, v)| k == "KIND_VAR" && v == "from-manifest"));
        // What the agent needs to run at all reaches its job as the agent got it: the launch's PATH (the open-url launcher's folder
        // first), and HOME.
        let path = job
            .iter()
            .find(|(k, _)| k == "PATH")
            .map(|(_, v)| v.as_str());
        assert_eq!(path, var(&text, "PATH"), "the agent's own PATH");
        if std::env::var_os("HOME").is_some() {
            let home = job
                .iter()
                .find(|(k, _)| k == "HOME")
                .map(|(_, v)| v.as_str());
            assert_eq!(home, var(&text, "HOME"));
        }
        // A structured agent (an adapter, started from a clean environment) has no recipe: its jobs are refused, never given the
        // node's environment, which is more than it got.
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn open_url_only_run_cannot_report_or_stand() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, program) = rig("open-only", r#"{"version":"1.0"}"#);
        sup.browser = Some(agora_platform::BrowserLauncher::install(&root, &program).unwrap());
        let a = sup
            .start(&start_request(&repo, &root), Instant::now())
            .unwrap();
        let text = wrote(&root);
        assert!(var(&text, crate::supervisor::REPORT_TOKEN_ENV).is_none());
        assert!(var(&text, crate::supervisor::REPORT_SOCKET_ENV).is_none());
        assert!(var(&text, crate::supervisor::OPEN_URL_SOCKET_ENV).is_some());
        let token = var(&text, crate::supervisor::OPEN_URL_TOKEN_ENV).unwrap();
        assert!(var(&text, "BROWSER").is_some());
        assert_eq!(sup.open_url_token(&a, token), Ok(()));
        assert_eq!(sup.open_url_token(&a, "different"), Err("token"));
        assert_eq!(sup.report_token(&a), None);
        assert!(matches!(
            sup.stand_facts(&a, Some((token, None)), "Stop"),
            Err("disabled")
        ));
        let report = crate::supervisor::HookReport {
            token,
            state: "idle",
            seq: 1,
            session: None,
        };
        assert!(sup.report_hook(&a, &report, Instant::now()).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_older_tool_is_started_as_before_with_no_flag_and_none_of_the_variables() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        // No `hostProtocol` in its answer: the screen rules and the typed wake stay.
        let (root, repo, mut sup, program) = rig("older", r#"{"version":"1.0"}"#);
        let spec = sup
            .kinds
            .get("hosty")
            .unwrap()
            .manifest
            .host
            .clone()
            .unwrap();
        assert!(matches!(
            sup.host_probes.choice(&program, &spec),
            crate::host_probe::Choice::Screen { .. }
        ));
        let a = sup
            .start(&start_request(&repo, &root), Instant::now())
            .unwrap();
        let text = wrote(&root);
        assert_eq!(text.lines().next().map(str::trim_end), Some("ARGS"));
        for name in crate::supervisor::HOST_ENV {
            assert_eq!(var(&text, name), None, "{name}");
        }
        assert_eq!(sup.report_token(&a), None);
        assert_eq!(sup.host_protocol(&a), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What the node itself inherited is never handed on (ADR-0118, ADR-0190 decision 5): every launch, host mode or not, takes the four
    /// names out of the inherited environment.
    #[test]
    fn every_launch_takes_the_four_host_variables_out_of_the_inherited_environment() {
        let (root, repo, mut sup, _program) = rig("inherited", r#"{"version":"1.0"}"#);
        let id = AgentId::new("agent-1");
        let extras = Extras {
            socket: Some(root.join("mesh.sock")),
            ..Default::default()
        };
        let plan = sup
            .plan_terminal(&id, "p", "hosty", &["x".to_string()], &repo, &extras)
            .unwrap();
        let removed = plan.env_removed();
        for name in crate::supervisor::HOST_ENV.into_iter().chain([
            crate::supervisor::OPEN_URL_SOCKET_ENV,
            crate::supervisor::OPEN_URL_TOKEN_ENV,
        ]) {
            assert!(removed.iter().any(|n| n == name), "{name} in {removed:?}");
        }
        let _ = (&mut sup, std::fs::remove_dir_all(&root));
    }

    /// t-12586: every launch of an agent turns off the permission option it was not given; one that has it, and a sign-in's command,
    /// get nothing added.
    #[test]
    fn a_launch_turns_off_the_permission_option_it_was_not_given() {
        let option = "[[launch.option]]\nid = \"skip\"\nlabel = \"Skip\"\nargs = [\"--yolo\"]\nskips_permissions = true\noff_args = [\"--no-yolo\"]\n";
        let (root, repo, sup, _program) = rig_with("off-args", r#"{"version":"1.0"}"#, option);
        let argv = |extras: &Extras| {
            sup.plan_terminal(
                &AgentId::new("agent-1"),
                "p",
                "hosty",
                &["x".to_string()],
                &repo,
                extras,
            )
            .unwrap()
            .argv()[1..]
                .to_vec()
        };
        assert_eq!(argv(&Extras::default()), ["--no-yolo"]);
        let options = |word: &str| Extras {
            options: vec![word.to_string()],
            ..Extras::default()
        };
        assert_eq!(argv(&options("--yolo")), ["--yolo"]);
        assert_eq!(argv(&options("--no-yolo")), ["--no-yolo"]);
        let sign_in = Extras {
            argv: vec!["login".to_string()],
            not_held: true,
            ..Extras::default()
        };
        assert_eq!(argv(&sign_in), ["login"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A kind whose launch starts a wrapper (`npx tool`, `env tool`, `sh -c ...`) is probed as the wrapper: it cannot be a host, so it
    /// keeps the screen rules; the manifest's first launch word must be the tool itself.
    #[test]
    fn a_kind_whose_launch_starts_a_wrapper_is_never_a_host() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, _program) = rig("wrapper", HOST);
        let manifest = Manifest::parse(&format!(
            "kind = \"wrapped\"\ndisplay_name = \"W\"\nversion = \"1\"\nmin_engine = {}\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\"]\n[host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\nversion_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n",
            agora_adapters::manifest::ENGINE_VERSION
        ))
        .unwrap();
        sup.register(manifest);
        let spec = sup
            .kinds
            .get("wrapped")
            .unwrap()
            .manifest
            .host
            .clone()
            .unwrap();
        let sh = std::path::Path::new("/bin/sh");
        assert!(matches!(
            sup.host_probes.choice(sh, &spec),
            crate::host_probe::Choice::Screen { .. }
        ));
        let _ = std::fs::remove_dir_all(&root);
        let _ = repo;
    }

    /// ADR-0190 decision 2 (slice 3): a host run's event words mean what the table says; only a report that names a word this node
    /// does not know is counted (a connection's first line that is no report names none).
    #[test]
    fn only_a_named_unknown_event_of_a_host_run_is_counted() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, program) = rig("count", HOST);
        let spec = sup
            .kinds
            .get("hosty")
            .unwrap()
            .manifest
            .host
            .clone()
            .unwrap();
        assert!(matches!(
            sup.host_probes.choice(&program, &spec),
            crate::host_probe::Choice::Host { .. }
        ));
        let a = sup
            .start(&start_request(&repo, &root), Instant::now())
            .unwrap();
        assert_eq!(sup.host_report_of(&a, None), Some(None));
        assert_eq!(sup.host_unknown_events(), 0);
        let end = sup.host_report_of(&a, Some("turn_end")).unwrap().unwrap();
        assert_eq!(end.state, Some("idle"));
        assert_eq!(sup.host_unknown_events(), 0);
        assert_eq!(sup.host_report_of(&a, Some("a_newer_word")), Some(None));
        assert_eq!(sup.host_unknown_events(), 1);
        assert_eq!(sup.host_report_of(&AgentId::new("nobody"), Some("x")), None);
        assert_eq!(sup.host_unknown_events(), 1);
        sup.stop(&a).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The real manifests name their program bare (`wstack`): the probe must see the file the launch finds on the `PATH`, never the bare
    /// name (which, as a path, names nothing, so the probe would say `Missing` and host mode would never start).
    #[test]
    fn a_bare_program_name_is_probed_as_the_file_the_path_finds() {
        let (root, _repo, sup, _program) = rig("bare", HOST);
        let found = sup.host_program("hosty", "sh").expect("sh is on the PATH");
        assert!(found.is_absolute(), "{found:?}");
        assert!(found.is_file(), "{found:?}");
        assert_eq!(
            sup.host_program("hosty", "no-such-program-agora-test"),
            None
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_launch_before_the_probe_has_answered_does_not_wait_for_it_and_is_the_screen_launch() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, program) = rig("cold", HOST);
        enum Event {
            Probe,
            Waiting,
            Launched,
        }
        let (events, seen) = std::sync::mpsc::channel();
        let (release, gate) = std::sync::mpsc::channel();
        let gate = Mutex::new(gate);
        // This instance's probe has no process deadline: it answers only after the test has seen the screen launch. Dropping the
        // sender after a failed assertion also releases it. The real program below still proves the launch's arguments/environment.
        let probes = Arc::get_mut(&mut sup.host_probes).unwrap();
        let probe_events = events.clone();
        probes.test_answer = Some(Arc::new(move || {
            let _ = probe_events.send(Event::Probe);
            gate.lock()
                .unwrap()
                .recv()
                .map_err(|_| crate::host_probe::NotHost::Failed)?;
            Ok(HOST.as_bytes().to_vec())
        }));
        let wait_events = events.clone();
        probes.test_waiting = Some(Arc::new(move || {
            let _ = wait_events.send(Event::Waiting);
        }));
        let spec = sup
            .kinds
            .get("hosty")
            .unwrap()
            .manifest
            .host
            .clone()
            .unwrap();
        let launched_root = root.clone();
        let launching = std::thread::spawn(move || {
            let a = sup
                .start(&start_request(&repo, &launched_root), Instant::now())
                .unwrap();
            let text = wrote(&launched_root);
            let _ = events.send(Event::Launched);
            (sup, a, text)
        });
        let (mut probed, mut launched, mut waited) = (false, false, false);
        while !probed || !launched {
            // A missing event's watchdog, never a comparison of launch/probe duration.
            match seen
                .recv_timeout(Duration::from_secs(30))
                .expect("the launch/probe gave no event")
            {
                Event::Probe => probed = true,
                Event::Launched => launched = true,
                Event::Waiting => {
                    waited = true;
                    break;
                }
            }
        }
        release.send(()).unwrap();
        let (mut sup, a, text) = launching.join().unwrap();
        let report_token = sup.report_token(&a);
        // Stop the launched child before reporting a deliberately restored blocking fault.
        sup.stop(&a).unwrap();
        assert!(!waited, "the launch entered a blocking probe wait");
        assert_eq!(text.lines().next().map(str::trim_end), Some("ARGS"));
        assert_eq!(var(&text, "AGORA_HOST_PROTOCOL"), None);
        assert_eq!(report_token, None);
        let until = Instant::now() + Duration::from_secs(30);
        while sup.host_probes.cached(&program, &spec).is_none() {
            assert!(
                Instant::now() < until,
                "the released probe never kept its answer"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(matches!(
            sup.host_probes.cached(&program, &spec),
            Some(crate::host_probe::Choice::Host { .. })
        ));
        drop(sup);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_second_launch_of_a_process_is_given_a_token_of_its_own() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let (root, repo, mut sup, program) = rig("tokens", HOST);
        let spec = sup
            .kinds
            .get("hosty")
            .unwrap()
            .manifest
            .host
            .clone()
            .unwrap();
        sup.host_probes.choice(&program, &spec);
        sup.cfg.limits.max_agents = Some(2);
        let a = sup
            .start(&start_request(&repo, &root), Instant::now())
            .unwrap();
        let first = var(&wrote(&root), "AGORA_REPORT_TOKEN").map(str::to_string);
        std::fs::remove_file(root.join("out")).unwrap();
        let mut second = start_request(&repo, &root);
        second.name = "two".into();
        let b = sup.start(&second, Instant::now()).unwrap();
        let other = var(&wrote(&root), "AGORA_REPORT_TOKEN").map(str::to_string);
        assert!(first.is_some() && other.is_some());
        assert_ne!(first, other);
        assert_eq!(first, sup.report_token(&a));
        assert_eq!(other, sup.report_token(&b));
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod hook_settings_by_handle {
    use super::*;

    /// t-10581 S3: a confined agent's file name never takes another agent's whose id begins with its own.
    #[test]
    fn an_agents_hooks_files_are_its_own_and_never_a_longer_ids() {
        let dir = std::env::temp_dir().join(format!("agora-hook-leaves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mine = [
            "agent-1.json",
            "agent-1.0123456789abcdef.json",
            "agent-1.powershell.json",
            "agent-1.direct.json",
        ];
        let others = [
            "agent-12.json",
            "agent-12.0123456789abcdef.json",
            "agent-12.powershell.json",
            "agent-12.direct.json",
            "agent-1.0123456789abcdef.powershell.json",
            "agent-1.short.json",
            "agent-1.0123456789abcdeg.json",
        ];
        for f in mine.iter().chain(&others) {
            std::fs::write(dir.join(f), "{}").unwrap();
        }
        super::config::remove_hooks_files(&dir, "agent-1");
        for f in mine {
            assert!(!dir.join(f).exists(), "{f}");
        }
        for f in others {
            assert!(dir.join(f).exists(), "{f}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// CI 50507649864: a hooks file a confined run's grant still holds (Windows: opened without delete sharing) is not left behind
    /// when the agent's end is said before the grant lets it go; it goes once it is let go.
    #[cfg(windows)]
    #[test]
    fn a_hooks_file_still_held_by_its_grant_goes_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("agora-hook-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let leaf = dir.join("agent-1.0123456789abcdef.json");
        std::fs::write(&leaf, "{}").unwrap();
        // The fixed name is tried once only: a restart may already have written it again.
        let fixed = dir.join("agent-1.json");
        std::fs::write(&fixed, "{}").unwrap();
        let fixed_held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&fixed)
            .unwrap();
        // As the grant holds it: read access, shared for reading only.
        let grant = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1) // FILE_SHARE_READ
            .open(&leaf)
            .unwrap();
        super::config::remove_hooks_files(&dir, "agent-1");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(leaf.exists(), "held: it cannot go yet");
        drop(grant);
        drop(fixed_held);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while leaf.exists() {
            assert!(
                std::time::Instant::now() < end,
                "the hooks file outlived its grant"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::thread::sleep(std::time::Duration::from_millis(600));
        assert!(fixed.exists(), "the fixed name is never retried");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-10581 S3 (ADR-0050 Amendment D): on Windows a confined run's hooks file is given by handle ([`HookLaunch::hook_settings`]),
    /// never through `read`, under a fresh name at each start, the earlier one removed; an unconfined run's is `<agent>.json` in `read`.
    #[test]
    fn a_confined_windows_run_gets_its_hooks_file_by_handle_under_a_fresh_name() {
        let bash = std::path::Path::new(r"C:\Program Files\Git\bin\bash.exe");
        if !agora_platform::HOOK_SETTINGS_BY_HANDLE || !bash.is_file() {
            eprintln!("skipped: hooks files are granted by handle only on Windows, with Git Bash");
            return;
        }
        let root =
            std::env::temp_dir().join(format!("agora-hooks-by-handle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let hooks = root.join("data").join("hooks");
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        let toml = format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 41\n\
             [process]\nlaunch = [\"k\"]\n[process.env]\nCLAUDE_CODE_GIT_BASH_PATH = {}\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\nwindows_shell = \"git_bash\"\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n\
             [status_line]\nwindows_bash_env = \"CLAUDE_CODE_GIT_BASH_PATH\"\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{settings_file}}\"]\n\
             [[status_line.window]]\npercent = \"a\"\nresets = \"b\"\nminutes = 300\n",
            toml_string(&bash.display().to_string())
        );
        sup.register(Manifest::parse(&toml).unwrap());
        sup.set_hooks_root(hooks.clone());
        let endpoint = agora_adapters::inject::Endpoint {
            command: root.join("agora.exe"),
            socket: root.join("mesh.sock"),
        };
        let id = AgentId::new("agent-1");
        let open = sup.hooks_for(&id, "p", "k", Some(&endpoint), None).unwrap();
        assert!(open.hook_settings.is_none());
        assert!(
            open.read.contains(&hooks.join("agent-1.json")),
            "{:?}",
            open.read
        );

        sup.set_sandbox(crate::sandbox::SandboxPolicy {
            level: crate::sandbox::Level::Worktree,
            ..Default::default()
        });
        let other = hooks.join("agent-12.0123456789abcdef.json");
        std::fs::write(&other, "{}").unwrap();
        let first = sup.hooks_for(&id, "p", "k", Some(&endpoint), None).unwrap();
        let given = first.hook_settings.clone().unwrap();
        assert_eq!(given.root, hooks);
        assert_eq!(given.journal, root.join("data").join("hook-grants"));
        assert_eq!(given.names.len(), 1);
        let leaf = hooks.join(&given.names[0]);
        assert!(given.names[0].starts_with("agent-1.") && leaf.is_file());
        assert_eq!(first.read, vec![endpoint.command.clone()]);
        assert!(
            first.args.iter().any(|a| a == &leaf.display().to_string()),
            "{:?}",
            first.args
        );
        assert!(
            !hooks.join("agent-1.json").exists(),
            "the earlier unconfined file is removed"
        );

        let second = sup.hooks_for(&id, "p", "k", Some(&endpoint), None).unwrap();
        let again = second.hook_settings.unwrap();
        assert_ne!(again.names, given.names, "a fresh name at each start");
        assert!(!leaf.exists() && hooks.join(&again.names[0]).is_file());
        assert!(other.exists(), "another agent's file stays");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn toml_string(s: &str) -> String {
        format!("'{s}'")
    }
}

/// ADR-0134 (t-6641): a run's files are read in the folder of the account it was launched with, also for a run taken up from the holder
/// after a node restart (`adopt_held` and `adopt_held_pipe` go through `restore`, which recalls the ledger's account): never the
/// ordinary folder for a run that started in an account.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod account_dir_tests {
    use super::*;

    #[test]
    fn a_recalled_account_names_the_run_s_folder_and_an_empty_one_none() {
        let root = std::env::temp_dir().join(format!("agora-sup-acctdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = crate::accounts::AccountStore::in_data(&root.join("data"));
        let work = store.add("k", "Work").unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.set_accounts(store.clone());
        sup.register(
            agora_adapters::Manifest::parse(
                "kind = \"acp\"\ndisplay_name = \"A\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = { argv = [\"opencode\", \"acp\"] }\n",
            )
            .unwrap(),
        );
        let (taken, plain, unknown) = (
            AgentId::new("taken-up"),
            AgentId::new("plain"),
            AgentId::new("unknown"),
        );
        // Through `restore`, as both take-up paths go (`adopt_held`, `adopt_held_pipe`): the ledger's account is the run's.
        sup.restore(Restore {
            account: Some(work.id.clone()),
            picked: false,
            id: taken.clone(),
            kind: "acp".into(),
            project: agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap(),
            folder: std::env::temp_dir(),
            directory: true,
            branch: String::new(),
            session: None,
            carry_on: false,
            private_config: None,
            fork_of: None,
            moved: None,
        })
        .unwrap();
        sup.recall_account(&plain, "");
        let want = store
            .ready_root(&work.id)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(sup.run_account_dir(&taken), Ok(Some(want)));
        assert_eq!(sup.run_account_dir(&plain), Ok(None));
        assert_eq!(sup.run_account_dir(&unknown), Ok(None));
        // Its folder gone: none of its files is read.
        std::fs::remove_dir_all(store.root(&work.id)).unwrap();
        assert_eq!(sup.run_account_dir(&taken), Err(()));
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// ADR-0197 (t-11275): a confined agent may read its own jobs' logs folder and nothing beside it (another agent's, the node's kept
/// queue); none while the node runs no jobs, and none for a name that is not an agent's.
#[test]
#[allow(clippy::unwrap_used)]
fn job_log_read_grant_is_the_agents_own_folder_only() {
    let data = std::env::temp_dir().join(format!("job-log-read-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir(&data).unwrap();
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("n"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    let mut profile = agora_platform::Sandbox::default();
    sup.grant_job_logs(&AgentId::new("agent-1"), &mut profile);
    assert!(profile.read.is_empty(), "no jobs here: no grant");
    sup.jobs_data = Some(data.clone());
    sup.grant_job_logs(&AgentId::new("agent-1"), &mut profile);
    let own = crate::jobs::run::agent_folder(&data, "agent-1")
        .unwrap()
        .real_path()
        .unwrap();
    assert_eq!(profile.read, vec![own.clone()]);
    assert_eq!(profile.node_reads, profile.read);
    assert!(profile.write.is_empty());
    assert!(!data.join("jobs/agent-2").exists());
    assert!(!profile
        .read
        .iter()
        .any(|p| p == &data.join("jobs") || p.ends_with("queue.json")));
    let mut other = agora_platform::Sandbox::default();
    sup.grant_job_logs(&AgentId::new("../agent-2"), &mut other);
    assert!(other.read.is_empty());
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
#[allow(clippy::unwrap_used)]
fn attachment_read_grant_is_scoped_to_the_launched_agent() {
    let data = std::env::temp_dir().join(format!("attachment-read-{}", std::process::id()));
    std::fs::create_dir(&data).unwrap();
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("n"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    sup.attachments_data = Some(data.clone());
    let mut profile = agora_platform::Sandbox::default();
    sup.grant_attachments(&AgentId::new("agent-1"), &mut profile);
    let own = crate::attachments::folder(&data, "agent-1")
        .unwrap()
        .real_path()
        .unwrap();
    assert_eq!(profile.read, vec![own]);
    assert_eq!(profile.node_reads, profile.read);
    assert!(profile.write.is_empty());
    assert!(!data.join("attachments/agent-2").exists());
    std::fs::remove_dir_all(data).unwrap();
}
