//! ADR-0122 Amendment C: a kind that takes one MCP file (`[mcp] shared_in_config`, WrongStack) is given, when it gets shared servers,
//! one `--mcp-config` naming the file outside the worktree that holds the node's mesh server and the shared servers; without shared
//! servers, the worktree file as before. A restart names the one file while it is there after the restart's prune (its mesh server
//! made again from the endpoint), and the worktree file once it is gone, so the agent never leaves the mesh. The agent is a shell
//! script that writes its arguments, waits for a gate, and exits non-zero; restarts are driven by `tick`.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "private_home/mod.rs"]
mod private_home;
use agora_adapters::inject::{config_json, Endpoint, SharedServer};
use agora_adapters::Manifest;
use agora_core::{NodeId, ProjectId};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, SharedGiven, StartRequest, Supervisor, SupervisorConfig,
    SupervisorEvent,
};
use agora_node::terminal::TerminalOptions;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn server(name: &str) -> SharedServer {
    SharedServer {
        name: name.into(),
        command: "npx".into(),
        args: vec![format!("{name}-server")],
        env: Vec::new(),
        url: String::new(),
        headers: Vec::new(),
    }
}

/// The arguments of each run of the agent, in the order they ran (each written once to a file of its own).
fn runs(reports: &Path, want: usize) -> Vec<Vec<String>> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let mut files: Vec<PathBuf> = std::fs::read_dir(reports)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_none())
            .collect();
        if files.len() >= want || Instant::now() > end {
            files.sort_by_key(|p| std::fs::metadata(p).unwrap().modified().unwrap());
            return files
                .iter()
                .map(|p| {
                    std::fs::read_to_string(p)
                        .unwrap()
                        .lines()
                        .map(str::to_string)
                        .collect()
                })
                .collect();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The names of the servers a file holds, sorted, and its `agora-mesh` entry.
fn servers_in(file: &Path) -> (Vec<String>, Value) {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let mut names: Vec<String> = v["mcpServers"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    names.sort();
    (names, v["mcpServers"]["agora-mesh"].clone())
}

/// The worktree file the node wrote for the agent (a selected folder's goes to the node's private folder for it), never the one file.
fn worktree_file(r: &Run) -> PathBuf {
    fn find(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                find(&p, out);
            } else if p.file_name().is_some_and(|n| n == ".agora-mcp.json") {
                out.push(p);
            }
        }
    }
    let mut found = Vec::new();
    find(&r.base, &mut found);
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

struct Run {
    base: PathBuf,
    own: PathBuf,
    reports: PathBuf,
    gate: PathBuf,
    record: PathBuf,
    socket: PathBuf,
    sup: Supervisor,
}

fn setup(name: &str, given: Vec<SharedServer>) -> Option<Run> {
    if !(agora_platform::PTY_SUPPORTED && Path::new("/bin/sh").exists()) {
        return None;
    }
    private_home::init();
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("one-mcp-file-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for d in ["own", "reports"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    let base = std::fs::canonicalize(&base).unwrap();
    let (own, reports, gate) = (base.join("own"), base.join("reports"), base.join("gate"));
    let record = base.join("shared/agents/agent-1.json");
    let script = format!(
        "printf '%s\\n' \"$@\" > {r}/run-$$.tmp && sleep 0.05 && mv {r}/run-$$.tmp {r}/run-$$; while [ ! -e {g} ]; do sleep 0.05; done; exit 3",
        r = reports.display(),
        g = gate.display()
    );
    let manifest = Manifest::parse(&format!(
        "kind = \"onefile\"\ndisplay_name = \"O\"\nversion = \"1\"\nmin_engine = 22\n[process]\nlaunch = [\"/bin/sh\", \"-c\", {script:?}, \"onefile\"]\n\
         [mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\nshared_in_config = true\n"
    ))
    .unwrap();
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    sup.register(manifest);
    let socket = base.join("mesh.sock");
    let ep_socket = socket.clone();
    sup.set_launch_hook(Box::new(move |_| {
        Some(Endpoint {
            command: PathBuf::from("/opt/agora"),
            socket: ep_socket.clone(),
        })
    }));
    let file = record.clone();
    sup.set_shared_hook(Box::new(move |_, _, _, servers, _| {
        assert!(servers, "a kind with shared_in_config takes servers");
        Some(SharedGiven {
            servers_file: file.clone(),
            servers: given.clone(),
            skills_dir: PathBuf::new(),
            skills: Vec::new(),
        })
    }));
    let kept = record.clone();
    sup.set_kept_shared_hook(Box::new(move |_, _| (kept.clone(), PathBuf::new())));
    Some(Run {
        base,
        own,
        reports,
        gate,
        record,
        socket,
        sup,
    })
}

fn start(r: &mut Run) {
    r.sup
        .start_selected(
            &StartRequest {
                kind: "onefile".into(),
                checkout: r.own.clone(),
                worktree_root: r.base.join("node").join("worktrees"),
                name: "a".into(),
                base: None,
            },
            ProjectId::directory("node-1", &r.own.to_string_lossy()),
            Path::new(""),
            false,
            Instant::now(),
        )
        .expect("first start");
}

/// Lets the running process exit and drives the restart; returns once the next run wrote its arguments.
fn crash_and_restart(r: &mut Run, runs_so_far: usize) -> Vec<Vec<String>> {
    std::fs::write(&r.gate, "").unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let mut events = Vec::new();
    while !events
        .iter()
        .any(|e| matches!(e, SupervisorEvent::Restarting { .. }))
    {
        assert!(Instant::now() < end, "no exit seen: {events:?}");
        events.extend(r.sup.tick(Instant::now()));
        std::thread::yield_now();
    }
    let _ = std::fs::remove_file(&r.gate);
    // A program that ended at once in a scope of its own starts again only after the check of the scopes (2 s at most).
    while agora_platform::own_scopes_checked_again() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let restarted = r.sup.tick(Instant::now() + Duration::from_secs(3600));
    assert!(
        restarted
            .iter()
            .any(|e| matches!(e, SupervisorEvent::Started { .. })),
        "{restarted:?}"
    );
    let all = runs(&r.reports, runs_so_far + 1);
    assert_eq!(all.len(), runs_so_far + 1, "{all:?}");
    all
}

#[test]
fn shared_servers_come_in_one_file_with_the_mesh_server_and_a_restart_keeps_the_mesh() {
    let Some(mut r) = setup("shared", vec![server("db"), server("docs")]) else {
        return;
    };
    // The restart's prune (`SharedItems::prune_for_restart`): `db` was revoked since the launch. The entry it leaves for the mesh
    // server is stale on purpose: the relaunch makes it again from the endpoint.
    let pruned = r.record.clone();
    let stale = Endpoint {
        command: PathBuf::from("/old/agora"),
        socket: r.socket.clone(),
    };
    let prunes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = std::sync::Arc::clone(&prunes);
    r.sup.set_restart_shared_hook(Box::new(move |_, _, _, _| {
        if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            std::fs::write(&pruned, config_json(&stale, &[server("docs")])).unwrap();
        } else {
            // A prune that could not write the file again removes it.
            let _ = std::fs::remove_file(&pruned);
        }
    }));
    start(&mut r);
    let first = runs(&r.reports, 1);
    assert_eq!(
        first[0],
        [
            "--mcp-config".to_string(),
            r.record.to_string_lossy().into_owned()
        ],
        "one flag, naming the file outside the worktree"
    );
    let (names, mesh) = servers_in(&r.record);
    assert_eq!(names, ["agora-mesh", "db", "docs"]);
    assert_eq!(mesh["command"], "/opt/agora");
    assert_eq!(
        mesh["args"],
        serde_json::json!(["mesh", "stdio", "--socket", r.socket.to_string_lossy()])
    );
    // The worktree file is still written, with the mesh server alone, for a person who runs the tool by hand there.
    let worktree_file = worktree_file(&r);
    let (names, worktree_mesh) = servers_in(&worktree_file);
    assert_eq!(names, ["agora-mesh"]);
    assert_eq!(
        worktree_mesh, mesh,
        "the two files' mesh servers never differ"
    );

    let both = crash_and_restart(&mut r, 1);
    assert_eq!(both[1], both[0], "the restart names the one file again");
    let (names, mesh) = servers_in(&r.record);
    assert_eq!(names, ["agora-mesh", "docs"], "the revoked server is gone");
    assert_eq!(mesh["command"], "/opt/agora", "the mesh server made again");

    let three = crash_and_restart(&mut r, 2);
    assert_eq!(
        three[2],
        [
            "--mcp-config".to_string(),
            worktree_file.to_string_lossy().into_owned()
        ],
        "the one file gone: the worktree file, so the agent keeps the mesh"
    );
    std::fs::write(&r.gate, "").unwrap();
    let base = r.base.clone();
    drop(r);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn without_shared_servers_the_launch_is_as_before() {
    let Some(mut r) = setup("none", Vec::new()) else {
        return;
    };
    start(&mut r);
    let first = runs(&r.reports, 1);
    let worktree_file = worktree_file(&r);
    assert_eq!(
        first[0],
        [
            "--mcp-config".to_string(),
            worktree_file.to_string_lossy().into_owned()
        ]
    );
    assert!(!r.record.exists(), "no file outside the worktree");
    let both = crash_and_restart(&mut r, 1);
    assert_eq!(both[1], both[0]);
    std::fs::write(&r.gate, "").unwrap();
    let base = r.base.clone();
    drop(r);
    let _ = std::fs::remove_dir_all(&base);
}
