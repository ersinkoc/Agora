//! ADR-0162 (b) step 1b, through the real holder (`agora hold`): a node's held start passes a login on a descriptor at link version 4,
//! and a holder below it keeps the agent with the login in its environment instead (T29), never dropping it and never moving the agent
//! out of the holder. Unix only (Windows passes no descriptor, t-4728).
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use agora_node::holder::{login_route, HolderHub, HolderSetup, LoginRoute};
use agora_node::holder_link::{StartRequest, LINK_VERSION_PASS};
use agora_platform::pass_bytes;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

/// A home whose node lock names this test, so the holder it starts admits it; the holder is ended when this is dropped.
struct Rig {
    root: PathBuf,
}

impl Rig {
    fn new(tag: &str) -> Rig {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "agora-hp-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        agora_platform::ensure_private_dir(&root.join("run")).unwrap();
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        std::fs::write(root.join("run/node.lock"), format!("{me} {start} test\n")).unwrap();
        Rig { root }
    }

    fn hub(&self) -> HolderHub {
        HolderHub::new(HolderSetup {
            home: self.root.clone(),
            exe: AGORA.into(),
        })
    }

    /// A start whose shell writes `what` (shell words) into `out`, then a final `.`.
    fn request(&self, agent: &str, what: &str, out: &Path) -> StartRequest {
        StartRequest {
            agent: agent.into(),
            argv: vec![
                "sh".into(),
                "-c".into(),
                format!(
                    "{{ {what}; echo .; }} > {o}.tmp; mv {o}.tmp {o}",
                    o = out.display()
                ),
            ],
            cwd: Some(self.root.display().to_string()),
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            cols: 80,
            rows: 24,
            ..StartRequest::default()
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Ok(text) = std::fs::read_to_string(self.root.join("run/hold.pid")) {
            if let Some(pid) = text.split_whitespace().next().and_then(|p| p.parse().ok()) {
                let _ = agora_platform::terminate_process(pid);
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn written(path: &Path) -> String {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let got = std::fs::read_to_string(path).unwrap_or_default();
        if got.ends_with(".\n") || Instant::now() > end {
            return got;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn a_holder_of_link_version_4_hands_the_held_agent_its_login_on_a_descriptor() {
    if !agora_platform::HOLDER_BUILT {
        return;
    }
    let rig = Rig::new("v4");
    let hub = rig.hub();
    let session = hub.session().expect("a holder");
    assert!(
        session.passing,
        "the holder of this build speaks link version 4"
    );
    let out = rig.root.join("v4.out");
    let request = rig.request(
        "a1",
        r#"cat /dev/fd/$LOGIN_FD; echo; echo "key=${LOGIN_KEY:-none}""#,
        &out,
    );
    let pass = pass_bytes("LOGIN_FD", b"sk-v4".to_vec()).unwrap();
    assert_eq!(login_route(session.link_version), LoginRoute::Descriptor);
    let (pid, _terminal) = session.start_passing(&request, &pass).unwrap();
    assert!(pid > 0);
    pass.close();
    // The login came on the descriptor, and in no variable.
    assert_eq!(written(&out), "sk-v4\nkey=none\n.\n");
    session.end_agent("a1").unwrap();
}

/// The lead's condition (agent-204, 2026-12-09): a holder below link version 4 gets a plain `Start` with the login in the environment,
/// and the agent is held (the holder started it), exactly as before ADR-0162. The route is chosen from the version before any pipe is
/// made; a passing start is never sent to such a holder.
#[test]
fn a_holder_below_link_version_4_keeps_the_agent_with_the_login_in_its_environment() {
    if !agora_platform::HOLDER_BUILT {
        return;
    }
    let rig = Rig::new("v3");
    let hub = rig.hub();
    hub.speak_below_passing();
    let session = hub.session().expect("a holder");
    assert!(!session.passing);
    assert!(session.link_version < LINK_VERSION_PASS);
    assert_eq!(login_route(session.link_version), LoginRoute::Environment);
    let out = rig.root.join("v3.out");
    let mut request = rig.request(
        "a1",
        r#"echo "key=${LOGIN_KEY:-none} fd=${LOGIN_FD:-none}""#,
        &out,
    );
    // Asked to pass one all the same, the session sends nothing and keeps nothing.
    let pass = pass_bytes("LOGIN_FD", b"sk-v3".to_vec()).unwrap();
    assert!(session.start_passing(&request, &pass).is_err());
    drop(pass);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!out.exists(), "nothing started");
    request.env.push(("LOGIN_KEY".into(), "sk-v3".into()));
    let (pid, _terminal) = session.start(&request).unwrap();
    assert!(pid > 0, "the holder started it: the agent is held");
    assert_eq!(written(&out), "key=sk-v3 fd=none\n.\n");
    session.end_agent("a1").unwrap();
}

/// ADR-0162 (b) step 2 (t-5251): a node's own start of a kind whose manifest names its login's descriptor variable, through the real
/// holder. Link version 4: the agent is held and reads the login from the pipe, its own name in no variable. Below it: held as well,
/// with the login in its environment (T29's window), and no descriptor variable.
fn held_login(below: bool) -> String {
    use agora_node::credentials::{Credentials, Secret, SecretStore};
    use agora_node::supervisor::{RestartPolicy, StartRequest, Supervisor, SupervisorConfig};
    let rig = Rig::new(if below { "sup-v3" } else { "sup-v4" });
    let out = rig.root.join("login.out");
    let script = format!(
        r#"{{ echo "key=${{FDK_KEY:-none}}"; if [ -n "${{FDK_KEY_FD:-}}" ]; then cat /dev/fd/$FDK_KEY_FD; echo; fi; echo .; }} > {o}.tmp; mv {o}.tmp {o}; sleep 30"#,
        o = out.display()
    );
    let launch = serde_json::to_string(&["/bin/sh", "-c", &script]).unwrap();
    let manifest = agora_adapters::Manifest::parse(&format!(
        "kind = \"fdk\"\ndisplay_name = \"fdk\"\nversion = \"1\"\nmin_engine = 25\n[process]\nlaunch = {launch}\n\
         [accounts]\ncredential_env = [\"FDK_KEY\"]\ncredential_fd_env = {{ FDK_KEY = \"FDK_KEY_FD\" }}\n"
    ))
    .unwrap();
    let store = SecretStore::in_data(&rig.root.join("data"));
    store
        .set("FDK_KEY", &Secret::new("sk-held").unwrap())
        .unwrap();
    let mut s = Supervisor::new(SupervisorConfig {
        node: agora_core::NodeId::new("hold-pass"),
        restart: RestartPolicy::default(),
        terminal: agora_node::terminal::TerminalOptions::default(),
        limits: agora_node::supervisor::NodeLimits::default(),
    });
    s.register(manifest);
    s.set_credentials(Credentials::new(
        store,
        [("fdk".to_string(), vec!["FDK_KEY".to_string()])].into(),
    ));
    let hub = std::sync::Arc::new(rig.hub());
    if below {
        hub.speak_below_passing();
    }
    s.set_holder(hub);
    let folder = rig.root.join("folder");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.to_string_lossy().into_owned();
    let id = s
        .start_in_directory(
            &StartRequest {
                kind: "fdk".into(),
                checkout: folder.clone(),
                worktree_root: rig.root.join("worktrees"),
                name: "login".into(),
                base: None,
            },
            agora_core::ProjectId::directory("hold-pass", &path),
            Instant::now(),
        )
        .expect("start");
    assert!(
        s.held_agents().0.contains(&id),
        "not started through the holder"
    );
    let got = written(&out);
    s.stop(&id).unwrap();
    got
}

#[test]
fn a_held_start_of_a_kind_that_reads_a_descriptor_gets_its_login_on_the_pipe() {
    if !agora_platform::HOLDER_BUILT {
        return;
    }
    assert_eq!(held_login(false), "key=none\nsk-held\n.\n");
}

#[test]
fn a_held_start_through_a_holder_below_version_4_gets_its_login_in_the_environment() {
    if !agora_platform::HOLDER_BUILT {
        return;
    }
    assert_eq!(held_login(true), "key=sk-held\n.\n");
}
