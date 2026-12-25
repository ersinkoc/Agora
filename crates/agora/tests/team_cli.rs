//! `agora team` with real `agora` processes: argument checks, a missing hub, an unknown agent, and changes to a team written by
//! the hub's shared board (ADR-0155, t-4578).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
mod short_socket;

use agora_hub::{enroll::Enrollment, server::now_ms, store::SqliteStore};
use agora_node::control::Client;
use agora_protocol::v1::{self, command_ok::Result as Answer, command_request::Command as Cmd};
use agora_tui::client::{Hub, Session, Update};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn agora(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(AGORA);
    c.args(args).env("AGORA_HOME", home).env("AGORA_LANG", "en");
    c
}

/// A folder of this test's own, under Cargo's target folder (never the system temp folder).
fn tmp(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("team-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn team(home: &Path, hub_dir: &Path, args: &[&str]) -> Output {
    agora(home, &[&["team"], args].concat())
        .arg("--hub-dir")
        .arg(hub_dir)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A hub of the test's own, on a free port; its folder is what `agora team` reads.
fn hub(root: &Path) -> (Proc, PathBuf) {
    let (dir, home) = (root.join("hub"), root.join("hub-home"));
    std::fs::create_dir_all(&home).unwrap();
    let mut child = agora(
        &home,
        &[
            "hub",
            "run",
            "--listen",
            "127.0.0.1:0",
            "--name",
            "localhost",
            "--hub-dir",
        ],
    )
    .arg(&dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("running on "), "{line}");
    (Proc(child), dir)
}

#[test]
fn a_wrong_command_line_is_refused_before_any_hub_is_reached() {
    let root = tmp("args");
    let nowhere = root.join("no-hub");
    let o = team(&root, &nowhere, &["role", "demo", "mac/agent-1", "boss"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(
        err(&o).contains("There is no role called boss."),
        "{}",
        err(&o)
    );
    let o = team(&root, &nowhere, &["lead", "demo", "agent-1"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(
        err(&o).contains("The arguments were not understood."),
        "{}",
        err(&o)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_machine_without_a_hub_is_told_where_to_run_it() {
    let root = tmp("nohub");
    let o = team(&root, &root.join("no-hub"), &["show", "demo"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("run it on the machine running your Agora"),
        "{}",
        err(&o)
    );
    assert!(o.stdout.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0155 (t-2125 slice 2b-3b): a hub that keeps teams answers `show` with the project's team (none yet here) and refuses a change
/// for an agent it does not know, changing nothing.
#[test]
fn a_hub_that_keeps_teams_shows_an_empty_one_and_refuses_an_agent_it_does_not_know() {
    let root = tmp("fence");
    let (_hub, dir) = hub(&root);
    let o = team(&root, &dir, &["show", "demo"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert_eq!(String::from_utf8_lossy(&o.stdout), "version\t0\n");
    assert!(
        err(&o).contains("Nobody in this project has a role yet."),
        "{}",
        err(&o)
    );
    for args in [
        &["lead", "demo", "mac/agent-1"][..],
        &["unbind", "demo", "mac/agent-1"],
    ] {
        let o = team(&root, &dir, args);
        assert_eq!(o.status.code(), Some(1), "{args:?}: {}", err(&o));
        assert!(
            err(&o).contains("Nothing was changed."),
            "{args:?}: {}",
            err(&o)
        );
        assert!(o.stdout.is_empty(), "{args:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

struct TestDir(PathBuf);

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Stop the fake agent before stopping its node, including if an assertion fails.
struct RunningAgent {
    local: Client,
    id: String,
}

impl Drop for RunningAgent {
    fn drop(&mut self) {
        let _ = self.local.call(Cmd::AgentStop(v1::AgentStop {
            agent_id: self.id.clone(),
            stop_helpers: false,
        }));
    }
}

fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn stdout(output: &Output) -> &str {
    assert!(output.status.success(), "{}", err(output));
    std::str::from_utf8(&output.stdout).unwrap()
}

fn start_node(
    root: &Path,
    hub_dir: &Path,
    url: &str,
    id: &str,
    project: &Path,
    socket: &Path,
) -> Proc {
    let home = root.join(id);
    fake_agent_bin::hide_installed_host(root, &home.join("manifests"));
    let store = SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
    let code = Enrollment::new(&store).create_code(now_ms()).unwrap();
    let output = agora(
        &home,
        &[
            "node", "enroll", "--hub", url, "--code", &code, "--id", id, "--ca",
        ],
    )
    .arg(hub_dir.join("ca.pem"))
    .output()
    .unwrap();
    stdout(&output);
    run_node(root, id, project, socket)
}

/// Runs the node `id`, which [`start_node`] enrolled.
fn run_node(root: &Path, id: &str, project: &Path, socket: &Path) -> Proc {
    Proc(
        agora(&root.join(id), &["node", "run", "--project"])
            .arg(project)
            .arg("--socket")
            .arg(socket)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

#[test]
fn team_cli_changes_the_team_on_the_hubs_shared_board() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let temp = TestDir(tmp("writer"));
    let root = &temp.0;
    let (_hub, hub_dir) = hub(root);
    let addr = std::fs::read_to_string(hub_dir.join("listen")).unwrap();
    let port = addr.trim().parse::<std::net::SocketAddr>().unwrap().port();
    let url = format!("wss://localhost:{port}");
    let endpoint = Hub {
        addr: addr.trim().into(),
        ca_pem: std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap(),
    };
    let token = std::fs::read_to_string(hub_dir.join("token")).unwrap();
    let owner = || Session::connect(&endpoint, token.trim()).unwrap();
    let snapshot = || match owner().next(Duration::from_secs(10)) {
        Update::Snapshot(s) => s,
        _ => panic!("the hub did not send its snapshot"),
    };

    // Two nodes report the same portable project so the owner can create a shared board on the hub.
    let uuid = "0123abcd-0123-4567-89ab-0123456789ab";
    let project = format!("id:{uuid}");
    let alpha = root.join("alpha-project");
    let beta = root.join("beta-project");
    for path in [&alpha, &beta] {
        std::fs::create_dir(path).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "commit",
                "-q",
                "--allow-empty",
                "--no-gpg-sign",
                "-m",
                "init",
            ],
        ] {
            let output = Command::new("git")
                .arg("-C")
                .arg(path)
                .args(args)
                .env("GIT_AUTHOR_NAME", "Test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "Test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com")
                .output()
                .unwrap();
            stdout(&output);
        }
        std::fs::write(
            path.join(".agent-project.json"),
            format!(r#"{{"project_id":"{uuid}"}}"#),
        )
        .unwrap();
    }
    let manifests = root.join("alpha/manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    let report = alpha.join("probe-{pid}.json");
    let launch = serde_json::to_string(&[
        fake_agent_bin::path().as_str(),
        "--probe-directory",
        report.to_str().unwrap(),
    ])
    .unwrap();
    std::fs::write(
        manifests.join("probe.toml"),
        format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
    ).unwrap();
    let sockets = short_socket::SocketDir::new(root, "team-cli");
    let alpha_socket = sockets.socket("a.sock");
    let beta_socket = sockets.socket("b.sock");
    let _alpha_node = start_node(root, &hub_dir, &url, "alpha", &alpha, &alpha_socket);
    let _beta_node = start_node(root, &hub_dir, &url, "beta", &beta, &beta_socket);

    let mut setup = owner();
    let edit = Cmd::BoardEdit(v1::BoardEdit {
        project_id: project.clone(),
        edit: Some(v1::board_edit::Edit::Create(v1::BoardTaskCreate {
            title: "Keep the shared board active".into(),
            ..Default::default()
        })),
    });
    let made = until("the hub to create the shared board", || {
        let edit = edit.clone();
        match setup.command_with_key("", edit, "first".into(), Duration::from_secs(10)) {
            Ok(v1::CommandOk {
                result: Some(Answer::BoardEdit(made)),
            }) => Some(made.task_id),
            Err(error) if error.code == "board.unavailable" => None,
            other => panic!("create shared task: {other:?}"),
        }
    });
    // ADR-0208: the hub takes the request's key to the board, so the same request again makes no second task.
    match setup.command_with_key("", edit, "first".into(), Duration::from_secs(10)) {
        Ok(v1::CommandOk {
            result: Some(Answer::BoardEdit(again)),
        }) => assert_eq!(again.task_id, made),
        other => panic!("create the shared task again: {other:?}"),
    }
    drop(setup);

    let mut local = Client::connect(&alpha_socket).unwrap();
    let reply = local
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "probe".into(),
            project_id: project.clone(),
            ..Default::default()
        }))
        .unwrap();
    let Ok(v1::CommandOk {
        result: Some(Answer::AgentStart(started)),
    }) = reply
    else {
        panic!("the node did not start the fake agent: {reply:?}");
    };
    let running = RunningAgent {
        local,
        id: started.agent_id,
    };
    let agent = format!("alpha/{}", running.id);
    until("the fake agent to start", || {
        std::fs::read_dir(&alpha)
            .unwrap()
            .flatten()
            .any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .and_then(|name| {
                        name.strip_prefix("probe-")?
                            .strip_suffix(".json")?
                            .parse()
                            .ok()
                    })
                    .is_some_and(agora_platform::process_exists)
            })
            .then_some(())
    });
    let live = until("the hub to see the agent's live run", || {
        snapshot().agents.into_iter().find(|a| {
            a.agent_id == agent
                && a.project_id == project
                && a.running
                && a.first_run_id.len() == 16
                && a.run_id.len() == 16
        })
    });

    let check_team = |version, role: v1::TeamRole, run: &[u8], shown, binding| {
        let snap = snapshot();
        assert!(
            snap.agents
                .iter()
                .any(|a| { a.agent_id == agent && a.running && a.run_id == live.run_id }),
            "the fake agent is still running under the same run"
        );
        let mut teams = snap.team.iter().filter(|t| t.project_id == project);
        let state = teams
            .next()
            .expect("the hub's snapshot holds the project team");
        assert!(teams.next().is_none(), "{:?}", snap.team);
        assert!(
            state.local_board_node_id.is_empty(),
            "the hub wrote {state:?}"
        );
        assert_eq!(state.team_version, version);
        assert_eq!(state.members.len(), 1);
        let member = &state.members[0];
        let identity = member.agent.as_ref().unwrap();
        assert_eq!(identity.node_id, "alpha");
        assert_eq!(identity.agent_id, running.id);
        assert_eq!(identity.first_run_id, live.first_run_id);
        assert_eq!(member.role(), role);
        assert_eq!(member.bound_run_id, run);
        let show = team(root, &hub_dir, &["show", &project]);
        assert_eq!(
            stdout(&show),
            format!("version\t{version}\n{shown}\t{agent}\t{binding}\n")
        );
    };

    let lead = team(root, &hub_dir, &["lead", &project, &agent]);
    assert_eq!(
        stdout(&lead).trim_end(),
        format!("{agent} leads {project} now (team version 1).")
    );
    check_team(1, v1::TeamRole::Leader, &live.run_id, "leader", "bound");

    let role = team(root, &hub_dir, &["role", &project, &agent, "developer"]);
    assert_eq!(
        stdout(&role).trim_end(),
        format!("{agent} is developer in {project} now (team version 2).")
    );
    check_team(
        2,
        v1::TeamRole::Developer,
        &live.run_id,
        "developer",
        "bound",
    );

    let unbind = team(root, &hub_dir, &["unbind", &project, &agent]);
    assert_eq!(
        stdout(&unbind).trim_end(),
        format!(
            "{agent} keeps its role in {project} with no running agent behind it (team version 3)."
        )
    );
    check_team(3, v1::TeamRole::Developer, &[], "developer", "not_bound");
}

/// ADR-0208: a new card on a machine's own board, asked for through the hub, is made once, though the machine was started again
/// between the two requests.
#[test]
fn a_new_card_on_a_machines_own_board_is_made_once_through_the_hub() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let temp = TestDir(tmp("once"));
    let root = &temp.0;
    let (_hub, hub_dir) = hub(root);
    let addr = std::fs::read_to_string(hub_dir.join("listen")).unwrap();
    let port = addr.trim().parse::<std::net::SocketAddr>().unwrap().port();
    let url = format!("wss://localhost:{port}");
    let endpoint = Hub {
        addr: addr.trim().into(),
        ca_pem: std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap(),
    };
    let token = std::fs::read_to_string(hub_dir.join("token")).unwrap();
    let folder = root.join("own");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(
        folder.join(".agent-project.json"),
        r#"{"project_id":"0123abcd-0123-4567-89ab-0123456789ac"}"#,
    )
    .unwrap();
    // The machine keeps its own board over a restart only for a project named here.
    std::fs::create_dir_all(root.join("alpha/data")).unwrap();
    std::fs::write(
        root.join("alpha/data")
            .join(agora_node::daemon::POLICY_FILE),
        "board.local_review = id:0123abcd-0123-4567-89ab-0123456789ac\n",
    )
    .unwrap();
    let sockets = short_socket::SocketDir::new(root, "team-once");
    let socket = sockets.socket("a.sock");
    // Each try is a new session: one opened before the machine came back may answer from before it.
    let send = |key: &str| {
        until("the machine's own board to answer", || {
            let edit = Cmd::BoardEdit(v1::BoardEdit {
                project_id: "id:0123abcd-0123-4567-89ab-0123456789ac".into(),
                edit: Some(v1::board_edit::Edit::Create(v1::BoardTaskCreate {
                    title: "Once".into(),
                    ..Default::default()
                })),
            });
            let mut owner = Session::connect(&endpoint, token.trim()).unwrap();
            match owner.command_with_key("alpha", edit, key.into(), Duration::from_secs(10)) {
                Ok(v1::CommandOk {
                    result: Some(Answer::BoardEdit(made)),
                }) => Some(made.task_id),
                // Not connected yet, or not yet again.
                Err(error) if ["node.offline", "node.unknown"].contains(&error.code.as_str()) => {
                    None
                }
                other => panic!("create the task: {other:?}"),
            }
        })
    };
    let node = start_node(root, &hub_dir, &url, "alpha", &folder, &socket);
    let made = send("k");
    drop(node);
    let _node = run_node(root, "alpha", &folder, &socket);
    assert_eq!(send("k"), made);
    assert_ne!(send("k2"), made);
}
