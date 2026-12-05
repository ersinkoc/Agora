//! ADR-0154: a kind's earlier conversations through a real node's command handling, with the fake agent (no real agents, accounts or
//! tokens): `AgentKinds` says the kind lists them, `AgentSessions` lists the folder's (and marks the one an agent holds), and a launch
//! that picks one runs the kind's resume command with it, is refused for one an agent holds or one the folder does not have, and never
//! starts a new conversation instead. Both the list and a picked start need the owner's device signature even on the node's own
//! socket (ADR-0154 decision 3); an ordinary start there needs none. The conversation is a session file written here, under this
//! test's own home folder.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "private_home/mod.rs"]
mod private_home;
#[path = "short_socket/mod.rs"]
mod short_socket;
use agora_node::{
    control::Client,
    daemon::{Node, NodeConfig},
    supervisor::NodeLimits,
};
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const SID: &str = "11111111-2222-4333-8444-555555555555";
const NODE: &str = "node-sessions";
static NONCE: AtomicU64 = AtomicU64::new(1);

fn supported() -> bool {
    agora_platform::PTY_SUPPORTED && agora_platform::LOCAL_SOCKETS_SUPPORTED
}

struct Env {
    root: PathBuf,
    folder: PathBuf,
    node: Option<Node>,
    /// The owner's own device, trusted by the node.
    key: EcdsaKeyPair,
    _sockets: short_socket::SocketDir,
}

impl Drop for Env {
    fn drop(&mut self) {
        self.node.take();
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Env {
    fn new(name: &str) -> Self {
        let home = private_home::init();
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("session-pick-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        let folder =
            std::env::temp_dir().join(format!("session-pick-work-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let probe = root.join("probe-{pid}.json").to_string_lossy().into_owned();
        let fake = fake_agent_bin::path();
        let launch = serde_json::to_string(&[&fake, "--probe-directory", &probe]).unwrap();
        let resume = serde_json::to_string(&[
            &fake,
            "--probe-directory",
            &probe,
            "--fake-resume",
            "{session_id}",
        ])
        .unwrap();
        // Each test has its own store folder under the shared home, so tests running at once never see each other's conversations.
        let store = home.join(format!(".probe-{name}"));
        std::fs::write(
            root.join("manifests/probe.toml"),
            format!(
                "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 3\n[process]\nlaunch = {launch}\n\
                 [session]\nid_args = [\"--fake-sid\", \"{{session_id}}\"]\n[resume]\nargv = {resume}\n\
                 [sessions]\nglob = \"{{config_dir}}/projects/*/*.jsonl\"\nconfig_dir = \"{{home}}/.probe-{name}\"\n\
                 id = \"sessionId\"\ncwd = \"cwd\"\ntime = \"timestamp\"\n"
            ),
        )
        .unwrap();
        std::fs::create_dir_all(store.join("projects/x")).unwrap();
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        agora_node::device_trust::confirm(
            &root
                .join("data")
                .join(agora_node::approvals::TRUSTED_DEVICES_FILE),
            "browser",
            key.public_key().as_ref(),
            true,
        )
        .unwrap();
        let sockets = short_socket::SocketDir::new(&root, &format!("sp-{name}"));
        let socket = sockets.socket("n.sock");
        let node = Node::start(&NodeConfig {
            resume_all: false,
            node_id: NODE.into(),
            socket,
            data_dir: root.join("data"),
            worktree_root: root.join("worktrees"),
            manifests_dir: root.join("manifests"),
            projects: vec![],
            limits: NodeLimits::default(),
        })
        .unwrap();
        Self {
            root,
            folder,
            node: Some(node),
            key,
            _sockets: sockets,
        }
    }

    fn client(&self) -> Client {
        Client::connect(self.node.as_ref().unwrap().socket().unwrap()).unwrap()
    }

    fn inspect(&self) -> v1::DirectoryInfo {
        match self
            .client()
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.folder.to_string_lossy().into_owned(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        }
    }

    /// A conversation of `session` recorded in `cwd`, in the kind's store of test `name`.
    fn conversation(&self, name: &str, session: &str, cwd: &str) {
        let line = serde_json::json!({
            "type": "user", "cwd": cwd, "sessionId": session,
            "timestamp": "2026-12-04T10:00:00.000Z", "message": {"role": "user", "content": "hi"}
        });
        let file = private_home::init().join(format!(".probe-{name}/projects/x/{session}.jsonl"));
        std::fs::write(&file, format!("{line}\n")).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(600);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|f| f.set_modified(old))
            .unwrap();
    }

    /// The owner's device signature over `message`, as `authorization`.
    fn sign(&self, message: impl FnOnce(&str, u64) -> Vec<u8>) -> v1::DirectoryAuthorization {
        let nonce = format!("{:032x}", NONCE.fetch_add(1, Ordering::SeqCst));
        let expires = agora_node::grants::now_ms() + 60_000;
        let signature = self
            .key
            .sign(&SystemRandom::new(), &message(&nonce, expires))
            .unwrap()
            .as_ref()
            .to_vec();
        v1::DirectoryAuthorization {
            device_id: "browser".into(),
            nonce,
            expires_at_ms: expires,
            signature,
        }
    }

    fn list(&self, path: &str, signed: bool) -> Result<Vec<v1::NativeSession>, v1::ErrorInfo> {
        let authorization = signed.then(|| {
            self.sign(|nonce, expires| {
                agora_node::directory::signed_message(
                    NODE, "sessions", path, "probe", "", false, false, nonce, expires,
                )
            })
        });
        let ok = self
            .client()
            .call(Cmd::AgentSessions(v1::AgentSessions {
                kind: "probe".into(),
                path: path.into(),
                authorization,
                ..Default::default()
            }))
            .unwrap()?;
        match ok.result {
            Some(Ok_::AgentSessions(r)) => Ok(r.sessions),
            other => panic!("{other:?}"),
        }
    }

    fn sessions(&self, path: &str) -> Vec<v1::NativeSession> {
        self.list(path, true).unwrap()
    }

    /// A launch in the folder; one that picks `session` is signed over `directory-action-v6` unless `unsigned`.
    fn launch_as(
        &self,
        info: &v1::DirectoryInfo,
        session: &str,
        unsigned: bool,
    ) -> Result<String, v1::ErrorInfo> {
        let authorization = (!session.is_empty() && !unsigned).then(|| {
            self.sign(|nonce, expires| {
                agora_node::directory::launch_signed_message_v6(
                    NODE,
                    &info.path,
                    "probe",
                    &info.project_id,
                    false,
                    false,
                    &[],
                    &[],
                    &[],
                    "",
                    session,
                    nonce,
                    expires,
                )
            })
        });
        let ok = self
            .client()
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: "probe".into(),
                resume_session_id: session.into(),
                authorization,
                ..Default::default()
            }))
            .unwrap()?;
        match ok.result {
            Some(Ok_::AgentLaunch(r)) => Ok(r.agent_id),
            other => panic!("{other:?}"),
        }
    }

    fn launch(&self, info: &v1::DirectoryInfo, session: &str) -> Result<String, v1::ErrorInfo> {
        self.launch_as(info, session, false)
    }

    fn reports(&self) -> Vec<Vec<String>> {
        std::fs::read_dir(&self.root)
            .unwrap()
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.starts_with("probe-") && name.ends_with(".json")
            })
            .filter_map(|e| {
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(e.path()).ok()?).ok()
            })
            .map(|v| {
                v["args"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a.as_str().unwrap().to_string())
                    .collect()
            })
            .collect()
    }

    fn wait_reports(&self, n: usize) -> Vec<Vec<String>> {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let r = self.reports();
            if r.len() >= n {
                return r;
            }
            assert!(Instant::now() < end, "no probe report");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn param(e: &v1::ErrorInfo, key: &str) -> String {
    match e.params.get(key).and_then(|p| p.value.as_ref()) {
        Some(v1::param_value::Value::Str(s)) => s.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_picked_conversation_is_listed_resumed_and_then_held() {
    if !supported() {
        return;
    }
    let e = Env::new("pick");
    let kinds = match e
        .client()
        .call(Cmd::AgentKinds(v1::AgentKinds {}))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentKinds(k)) => k.kinds,
        other => panic!("{other:?}"),
    };
    assert!(kinds.iter().find(|k| k.kind == "probe").unwrap().sessions);
    let info = e.inspect();
    e.conversation("pick", SID, &info.path);
    e.conversation("pick", "22222222-2222-4222-8222-222222222222", "/elsewhere");

    // Not without the owner's signature, even on the node's own socket: neither the list nor a start of one.
    let refused = e.list(&info.path, false).unwrap_err();
    assert_eq!(refused.code, "approval.signature_invalid", "{refused:?}");
    let refused = e.launch_as(&info, SID, true).unwrap_err();
    assert_eq!(refused.code, "approval.signature_invalid", "{refused:?}");
    assert!(e.reports().is_empty(), "nothing started");

    // Only this folder's conversation, held by nobody.
    let listed = e.sessions(&info.path);
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].session_id, SID);
    assert_eq!(
        listed[0].open_state,
        v1::NativeSessionOpenState::None as i32
    );

    // One the folder does not have is refused, and nothing starts in its place.
    for missing in [
        "22222222-2222-4222-8222-222222222222",
        "33333333-3333-4333-8333-333333333333",
        "-rf",
    ] {
        let refused = e.launch(&info, missing).unwrap_err();
        assert_eq!(refused.code, "agent.session_not_found", "{missing}");
        assert_eq!(param(&refused, "kind"), "probe");
    }
    assert!(e.reports().is_empty(), "nothing started");

    // The picked one runs the kind's resume command with its id, never a new id of the node's.
    let agent = e.launch(&info, SID).unwrap();
    let reports = e.wait_reports(1);
    let args = &reports[0];
    let at = args.iter().position(|a| a == "--fake-resume").unwrap();
    assert_eq!(args[at + 1], SID);
    assert!(!args.iter().any(|a| a == "--fake-sid"), "{args:?}");

    // The session ledger on disk names the picked conversation, marked as picked, by the time the start is answered: the agent's own
    // Resume continues it later, and a restart right after never replaces it with a new one.
    let on_disk = agora_node::ledger::read_entries(&e.root.join("data"))
        .unwrap()
        .into_iter()
        .find(|x| x.agent_id == agent)
        .unwrap();
    assert_eq!(
        (on_disk.session_id.as_str(), on_disk.picked),
        (SID, true),
        "{on_disk:?}"
    );

    // Now held: listed as running by that agent, and a second start of it is refused.
    let listed = e.sessions(&info.path);
    assert_eq!(
        (listed[0].open_state, listed[0].open_agent_id.as_str()),
        (v1::NativeSessionOpenState::Running as i32, agent.as_str())
    );
    let refused = e.launch(&info, SID).unwrap_err();
    assert_eq!(refused.code, "agent.session_in_use");
    assert_eq!(param(&refused, "agent_id"), agent);

    // A new conversation still starts with the node's own id, and is not marked as picked.
    let plain = match e
        .client()
        .call_with_key(
            "launch-key",
            Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: "probe".into(),
                ..Default::default()
            }),
        )
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentLaunch(r)) => r.agent_id,
        other => panic!("{other:?}"),
    };
    // A picked start is verified even under the key of an earlier answer: that answer never stands in for its signature.
    let replayed = e
        .client()
        .call_with_key(
            "launch-key",
            Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: "probe".into(),
                resume_session_id: SID.into(),
                ..Default::default()
            }),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(replayed.code, "approval.signature_invalid", "{replayed:?}");
    let on_disk = agora_node::ledger::read_entries(&e.root.join("data"))
        .unwrap()
        .into_iter()
        .find(|x| x.agent_id == plain)
        .unwrap();
    assert!(!on_disk.picked, "{on_disk:?}");
    let reports = e.wait_reports(2);
    assert!(
        reports.iter().any(|a| a.iter().any(|x| x == "--fake-sid")),
        "{reports:?}"
    );
}
