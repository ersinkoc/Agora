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
mod resume_git;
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
        Self::with_process(name, "")
    }

    /// As [`Env::new`], with `process` as further lines of the kind's `[process]`.
    fn with_process(name: &str, process: &str) -> Self {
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
                "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 38\n[process]\nlaunch = {launch}\n{process}\
                 [session]\nid_args = [\"--fake-sid\", \"{{session_id}}\"]\n[resume]\nargv = {resume}\n\
                 [sessions]\nlaunch_args = true\nappend_system_prompt = true\nglob = \"{{config_dir}}/projects/*/*.jsonl\"\nconfig_dir = \"{{home}}/.probe-{name}\"\n\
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
            manifests_dir: fake_agent_bin::guarded_manifests(root.join("manifests")),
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

// ADR-0209: a new launch that picks a conversation is not a resume of an agent.
#[test]
fn picking_a_conversation_after_a_first_commit_requires_the_current_project() {
    if !supported() {
        return;
    }
    let e = Env::new("pick-git");
    let info = e.inspect();
    e.conversation("pick-git", SID, &info.path);
    resume_git::first_commit(std::path::Path::new(&info.path));
    let err = e.launch(&info, SID).unwrap_err();
    assert_eq!(err.code, "protocol.invalid_message");
    assert_eq!(param(&err, "field"), "directory.project_id");
    assert!(e.reports().is_empty());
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

#[test]
fn signed_restart_keeps_id_and_refuses_a_stale_or_changed_plan() {
    if !supported() {
        return;
    }
    let e = Env::new("restart");
    let info = e.inspect();
    e.conversation("restart", SID, &info.path);
    let agent = e.launch(&info, SID).unwrap();
    verify_restart(&e, &info, agent, None);
}

/// How a test stops `agent` and asks for its restart's plan, and how it restarts it: on a new conversation (`new`), with the signature
/// over something else (`change`).
#[allow(clippy::type_complexity)]
fn restarts<'a>(
    e: &'a Env,
    info: &'a v1::DirectoryInfo,
    agent: &'a str,
) -> (
    impl Fn() -> v1::AgentRestartPlan + 'a,
    impl Fn(&v1::AgentRestartPlan, bool, bool) -> Result<v1::CommandOk, v1::ErrorInfo> + 'a,
) {
    let stop = move || {
        e.client()
            .call(Cmd::AgentStop(v1::AgentStop {
                agent_id: agent.to_string(),
                stop_helpers: false,
            }))
            .unwrap()
            .unwrap();
        let start = Instant::now();
        loop {
            let query = Cmd::AgentRestart(v1::AgentRestart {
                agent_id: agent.to_string(),
                authorization: Some(e.sign(|n, t| {
                    agora_node::directory::signed_message(
                        NODE,
                        "restart_plan",
                        agent,
                        "plan",
                        "",
                        false,
                        false,
                        n,
                        t,
                    )
                })),
                ..Default::default()
            });
            let reply = e.client().call(query).unwrap();
            if let Ok(v1::CommandOk {
                result: Some(Ok_::AgentRestartPlan(p)),
            }) = &reply
            {
                return p.clone();
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{reply:?} {:?}",
                agora_node::ledger::read_entries(&e.root.join("data"))
            );
            std::thread::sleep(Duration::from_millis(40));
        }
    };
    let restart = move |p: &v1::AgentRestartPlan, new: bool, change: bool| {
        let mut fields = vec![
            agent.to_string(),
            p.run_id.clone(),
            info.path.clone(),
            info.project_id.clone(),
            "probe".into(),
            "none".into(),
            "0".into(),
            "0".into(),
            "0".into(),
            p.session_id.clone(),
            u8::from(new).to_string(),
        ];
        if !p.prompt_revision.is_empty() {
            fields.push(p.prompt_revision.clone());
        }
        let data = agora_node::directory::signed_list(&fields);
        let hash = agora_node::device_trust::hex(
            ring::digest::digest(&ring::digest::SHA256, data.as_bytes()).as_ref(),
        );
        e.client()
            .call(Cmd::AgentRestart(v1::AgentRestart {
                agent_id: agent.to_string(),
                authorization: Some(e.sign(|n, t| {
                    agora_node::directory::signed_message(
                        NODE, "restart", agent, &hash, "", false, false, n, t,
                    )
                })),
                plan: Some(p.clone()),
                new_session: new ^ change,
            }))
            .unwrap()
    };
    (stop, restart)
}

fn verify_restart(e: &Env, info: &v1::DirectoryInfo, agent: String, prompt: Option<&str>) {
    let (stop, restart) = restarts(e, info, &agent);
    e.wait_reports(1);
    let plan = stop();
    if let Some(revision) = prompt {
        assert_eq!(plan.prompt_revision, revision);
        let mut substituted = plan.clone();
        substituted.prompt_revision.clear();
        assert!(restart(&substituted, true, false).is_err());
        assert!(
            matches!(restart(&plan, true, false).unwrap().result, Some(Ok_::AgentLaunch(r)) if r.agent_id == agent)
        );
        let reports = e.wait_reports(2);
        for argv in reports {
            assert!(argv
                .windows(2)
                .any(|p| p == ["--append-system-prompt", "Check syntax and tests."]));
        }
        assert_eq!(stop().prompt_revision, revision);
        return;
    }
    assert_eq!(plan.session_id, SID);
    assert_eq!(
        restart(&plan, false, true).unwrap_err().code,
        "approval.signature_invalid"
    );
    assert!(
        matches!(restart(&plan,false,false).unwrap().result,Some(Ok_::AgentLaunch(r)) if r.agent_id==agent)
    );
    e.wait_reports(2);
    assert!(restart(&plan, false, false).is_err());
    let next = stop();
    assert_ne!(plan.run_id, next.run_id);
    assert!(restart(&plan, false, false).is_err());
    assert!(
        matches!(restart(&next,true,false).unwrap().result,Some(Ok_::AgentLaunch(r)) if r.agent_id==agent)
    );
    e.wait_reports(3);
    let fresh = stop();
    assert_ne!(fresh.session_id, SID);
    e.client()
        .call(Cmd::AgentForget(v1::AgentForget {
            agent_id: agent.clone(),
        }))
        .unwrap()
        .unwrap();
    assert!(restart(&fresh, true, false).is_err());
}

#[test]
fn signed_prompt_launch_rejects_modified_text_and_pins_the_approved_revision() {
    check_prompt_launch(false);
    check_prompt_launch(true);
}

fn check_prompt_launch(private: bool) {
    use agora_node::directory::signed_list;
    use agora_protocol::share::{signed_message, Action};
    if !supported() {
        return;
    }
    let e = Env::new("prompt");
    let info = e.inspect();
    let item = v1::ShareItem {
        name: "review".into(),
        kind: v1::ShareItemKind::SystemPrompt as i32,
        system_prompt: Some(Box::new(v1::SystemPromptDef {
            description: "Review".into(),
            text: "Check syntax and tests.".into(),
        })),
        ..Default::default()
    };
    let hash = agora_node::shared_items::item_hash(&item);
    let scope = v1::ShareScope {
        project_id: info.project_id.clone(),
        kinds: vec!["probe".into()],
    };
    let now = agora_node::grants::now_ms();
    let msg = signed_message(Action::Publish, &item.name, &hash, &scope, now);
    let msg = if private {
        [b"private-prompt-v1\0".as_slice(), &msg].concat()
    } else {
        msg
    };
    let signature = e
        .key
        .sign(&SystemRandom::new(), &msg)
        .unwrap()
        .as_ref()
        .to_vec();
    let digest = |data: &[u8]| {
        agora_node::device_trust::hex(ring::digest::digest(&ring::digest::SHA256, data).as_ref())
    };
    let revision = digest(signed_list(&["browser".into(), digest(&msg)]).as_bytes());
    let word = v1::ShareItemSigned {
        name: item.name.clone(),
        signer_device_id: "browser".into(),
        item: Some(item),
        item_hash: hash,
        scope: Some(scope),
        issued_ms: now,
        signature,
    };
    let launch = |word: v1::ShareItemSigned, rev: &str| {
        let key = digest(
            signed_list(&[
                info.project_id.clone(),
                "probe".into(),
                "0".into(),
                "0".into(),
                "0".into(),
                "0".into(),
                "0".into(),
                "".into(),
                "".into(),
                rev.into(),
            ])
            .as_bytes(),
        );
        let authorization = e.sign(|n, t| {
            agora_node::directory::signed_message(
                NODE,
                "prompt_launch",
                &info.path,
                &key,
                "",
                false,
                false,
                n,
                t,
            )
        });
        let launch = v1::AgentLaunch {
            path: info.path.clone(),
            project_id: info.project_id.clone(),
            kind: "probe".into(),
            authorization: Some(authorization),
            ..Default::default()
        };
        e.client()
            .call(Cmd::AgentPromptLaunch(Box::new(v1::AgentPromptLaunch {
                launch: Some(launch),
                prompt: Some(word),
            })))
            .unwrap()
    };
    let mut changed = word.clone();
    changed
        .item
        .as_mut()
        .unwrap()
        .system_prompt
        .as_mut()
        .unwrap()
        .text
        .push('!');
    assert!(launch(changed, &revision).is_err());
    assert_eq!(
        launch(word.clone(), "other").unwrap_err().code,
        "approval.signature_invalid"
    );
    assert!(e.reports().is_empty());
    let Some(Ok_::AgentLaunch(started)) = launch(word, &revision).unwrap().result else {
        panic!("missing start")
    };
    let reports = e.wait_reports(1);
    assert!(reports[0]
        .windows(2)
        .any(|p| p == ["--append-system-prompt", "Check syntax and tests."]));
    let entry = agora_node::ledger::read_entries(&e.root.join("data"))
        .unwrap()
        .into_iter()
        .find(|r| r.agent_id == started.agent_id)
        .unwrap();
    assert_eq!(entry.prompt_revision, revision);
    let review = |signed: bool| {
        let auth = signed.then(|| {
            e.sign(|nonce, expires| {
                agora_node::directory::signed_message(
                    NODE,
                    "prompt_review",
                    &started.agent_id,
                    "read",
                    "",
                    false,
                    false,
                    nonce,
                    expires,
                )
            })
        });
        e.client()
            .call(Cmd::AgentPromptReview(Box::new(v1::AgentPromptReview {
                agent_id: started.agent_id.clone(),
                authorization: auth,
                ..Default::default()
            })))
            .unwrap()
    };
    assert!(review(false).is_err());
    let Some(Ok_::AgentPromptDetails(details)) = review(true).unwrap().result else {
        panic!("missing prompt details")
    };
    assert_eq!(details.revision, revision);
    assert_eq!(details.name, "review");
    assert_eq!(details.text, "Check syntax and tests.");
    assert!(details.replacement_revision.is_empty());
    verify_restart(&e, &info, started.agent_id, Some(&revision));
}

/// t-13632: the supervision loop lists the agents under the supervisor's lock and writes what it saw into the ledger after it let the lock
/// go. A person who restarts an agent in between has the new run's record: the loop's list is of the run before and must not go over it.
#[test]
fn a_look_from_before_a_restart_writes_nothing_over_the_new_run() {
    if !supported() {
        return;
    }
    let e = Env::new("late-look");
    let info = e.inspect();
    e.conversation("late-look", SID, &info.path);
    let agent = e.launch(&info, SID).unwrap();
    e.wait_reports(1);
    let node = e.node.as_ref().unwrap();
    let picked = || node.ledger.get(&agent).unwrap().picked;
    assert!(picked(), "started on a conversation the person picked");
    // The loop has its list (the agent runs the picked conversation) and has written nothing of it yet.
    node.hold_after_list(true);
    let (plan, restart) = restarts(&e, &info, &agent);
    let stopped = plan();
    restart(&stopped, true, false).unwrap();
    assert!(!picked(), "the new run is on a new conversation");
    // The loop writes what it saw, and stops before it looks again.
    let turns = node.hold_supervision(true);
    node.hold_after_list(false);
    let until = Instant::now() + Duration::from_secs(20);
    while node.hold_supervision(true) == turns {
        assert!(Instant::now() < until, "the loop never came round");
        std::thread::sleep(Duration::from_millis(10));
    }
    let late = picked();
    node.hold_supervision(false);
    assert!(!late, "the run before it was written over the new one");
}

/// t-13637: a run the loop itself starts again after a crash is in the ledger with its process within the same turn: a node that ends
/// before the next one leaves a record the next node finds the process by. The agent names its own way to the user's service manager, so
/// it is not started in a scope of its own: there its pid is `systemd-run`'s for a moment, which a turn leaves for the next one on purpose.
#[test]
fn a_run_the_loop_starts_again_is_recorded_with_its_process_in_the_same_turn() {
    if !supported() {
        return;
    }
    let e = Env::with_process(
        "own-restart",
        "env = { XDG_RUNTIME_DIR = \"/nonexistent-agora-t13637\", DBUS_SESSION_BUS_ADDRESS = \"unix:path=/nonexistent-agora-t13637/bus\" }\n",
    );
    let info = e.inspect();
    e.conversation("own-restart", SID, &info.path);
    let agent = e.launch(&info, SID).unwrap();
    e.wait_reports(1);
    let node = e.node.as_ref().unwrap();
    let entry = || node.ledger.get(&agent).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while entry().process().is_none() {
        assert!(Instant::now() < until, "never recorded");
        std::thread::sleep(Duration::from_millis(10));
    }
    let (first, process) = (entry().run, entry().process().unwrap());
    agora_platform::kill_process_if_same(&process).unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while entry().run == first {
        assert!(Instant::now() < until, "never started again");
        std::thread::sleep(Duration::from_millis(1));
    }
    // The turn that started it ends, and no other begins.
    let turns = node.hold_supervision(true);
    while node.hold_supervision(true) == turns {
        std::thread::sleep(Duration::from_millis(5));
    }
    let now = entry();
    node.hold_supervision(false);
    let written = now.process().expect("a process");
    assert_ne!(
        (written.pid, written.started),
        (process.pid, process.started),
        "still the ended run's process"
    );
}
