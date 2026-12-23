//! ADR-0122 decision 5: a kind that takes shared MCP servers as flags (`[mcp] server_flag`, Codex) is given at a restart after a crash
//! what its servers' file holds after the restart's prune, never the first launch's flags: a server revoked since does not come back.
//! The agent is a shell script that writes its arguments, waits for a gate, and exits non-zero; restarts are driven by `tick`.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "private_home/mod.rs"]
mod private_home;
use agora_adapters::inject::{shared_json, Endpoint, SharedServer};
use agora_adapters::Manifest;
use agora_core::{NodeId, ProjectId};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, SharedGiven, StartRequest, Supervisor, SupervisorConfig,
    SupervisorEvent,
};
use agora_node::terminal::TerminalOptions;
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

#[test]
fn a_restart_gives_the_servers_the_pruned_record_holds_not_the_first_launchs() {
    if !(agora_platform::PTY_SUPPORTED && Path::new("/bin/sh").exists()) {
        return;
    }
    private_home::init();
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("restart-server-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (own, reports, gate) = (base.join("own"), base.join("reports"), base.join("gate"));
    for d in [&own, &reports] {
        std::fs::create_dir_all(d).unwrap();
    }
    let base = std::fs::canonicalize(&base).unwrap();
    let own = base.join("own");
    let record = base.join("shared/agent-1.json");
    let script = format!(
        "printf '%s\\n' \"$@\" > {r}/run-$$.tmp && sleep 0.05 && mv {r}/run-$$.tmp {r}/run-$$; while [ ! -e {g} ]; do sleep 0.05; done; exit 3",
        r = reports.display(),
        g = gate.display()
    );
    let manifest = Manifest::parse(&format!(
        "kind = \"flaggy\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 11\n[process]\nlaunch = [\"/bin/sh\", \"-c\", {script:?}, \"flaggy\"]\n\
         [mcp]\nmethod = \"cli_flag\"\nflag = [\"--mesh\"]\nserver_flag = [\"--server\", \"{{server_name}}\"]\n"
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
    sup.set_launch_hook(Box::new(move |_| {
        Some(Endpoint {
            command: PathBuf::from("/opt/agora"),
            socket: socket.clone(),
        })
    }));
    let file = record.clone();
    sup.set_shared_hook(Box::new(move |_, _, _, _, _| {
        Some(SharedGiven {
            servers_file: file.clone(),
            servers: vec![server("db"), server("docs")],
            skills_dir: PathBuf::new(),
            skills: Vec::new(),
        })
    }));
    let kept = record.clone();
    sup.set_kept_shared_hook(Box::new(move |_, _| (kept.clone(), PathBuf::new())));
    // The restart's prune (`SharedItems::prune_for_restart`): `db` was revoked since the launch.
    let pruned = record.clone();
    sup.set_restart_shared_hook(Box::new(move |_, _, _, _| {
        std::fs::write(&pruned, shared_json(&[server("docs")])).unwrap();
    }));
    sup.start_selected(
        &StartRequest {
            kind: "flaggy".into(),
            checkout: own.clone(),
            worktree_root: base.join("node").join("worktrees"),
            name: "a".into(),
            base: None,
        },
        ProjectId::directory("node-1", &own.to_string_lossy()),
        Path::new(""),
        false,
        Instant::now(),
    )
    .expect("first start");
    let first = runs(&reports, 1);
    assert_eq!(first[0], ["--mesh", "--server", "db", "--server", "docs"]);

    std::fs::write(&gate, "").unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let mut events = Vec::new();
    while !events
        .iter()
        .any(|e| matches!(e, SupervisorEvent::Restarting { .. }))
    {
        assert!(Instant::now() < end, "no exit seen: {events:?}");
        events.extend(sup.tick(Instant::now()));
        std::thread::yield_now();
    }
    let _ = std::fs::remove_file(&gate);
    // A program that ended at once in a scope of its own starts again only after the check of the scopes (2 s at most).
    while agora_platform::own_scopes_checked_again() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let restarted = sup.tick(Instant::now() + Duration::from_secs(3600));
    assert!(
        restarted
            .iter()
            .any(|e| matches!(e, SupervisorEvent::Started { .. })),
        "{restarted:?}"
    );
    let both = runs(&reports, 2);
    assert_eq!(both.len(), 2, "{both:?}");
    assert_eq!(
        both[1],
        ["--mesh", "--server", "docs"],
        "the revoked server is gone"
    );
    std::fs::write(&gate, "").unwrap();
    drop(sup);
    let _ = std::fs::remove_dir_all(&base);
}
