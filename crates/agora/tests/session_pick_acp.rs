//! ADR-0154 Amendment A end to end: a chat kind (`[structured] acp`) run by the real bridge (`agora acp-bridge`) whose conversations are
//! kept one JSON document each (`[sessions] format = "document"`). A real node lists the folder's conversations from their heads, a
//! signed launch that picks one loads that exact conversation (`session/load`), the session ledger marks it as picked, and an agent
//! that cannot load one is refused: nothing is started and no new conversation stands in for the picked one. The agent is the fake ACP
//! agent and the conversations are files written here, under this test's own home folder; never a real agent or a real profile.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "../../agora-node/tests/private_home/mod.rs"]
mod private_home;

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
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
const NODE: &str = "node-acp-sessions";
const SID: &str = "sess_01PICKEDPICKEDPICKEDPICK";
static NONCE: AtomicU64 = AtomicU64::new(1);

struct Env {
    root: PathBuf,
    folder: PathBuf,
    node: Option<Node>,
    key: EcdsaKeyPair,
}

impl Drop for Env {
    fn drop(&mut self) {
        if let Some(node) = &self.node {
            let ids: Vec<_> = node
                .supervisor
                .lock()
                .unwrap()
                .list()
                .into_iter()
                .map(|v| v.id)
                .collect();
            for id in ids {
                let _ = node.supervisor.lock().unwrap().stop(&id);
            }
        }
        self.node.take();
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Env {
    /// A node with two chat kinds keeping conversations in `~/.acp-<name>`: `chat`, whose agent loads one (`--load-session`), and
    /// `noload`, whose agent offers no `loadSession`.
    fn new(name: &str) -> Option<Self> {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return None;
        }
        let home = private_home::init();
        // The node runs `acp-bridge` from this binary, not from the test's own.
        std::env::set_var("AGORA_ACP_BRIDGE", AGORA);
        let root = std::env::temp_dir().join(format!("acp-pick-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        let folder =
            std::env::temp_dir().join(format!("acp-pick-work-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let fake = fake_agent_bin::path();
        for (kind, args) in [
            ("chat", "\"--acp\", \"--load-session\""),
            ("noload", "\"--acp\""),
            (
                "slow",
                "\"--acp\", \"--load-session\", \"--load-wait-ms=1500\"",
            ),
            (
                "refuse",
                "\"--acp\", \"--load-session\", \"--load-refuse=1\"",
            ),
        ] {
            std::fs::write(
                root.join(format!("manifests/{kind}.toml")),
                format!(
                    "kind = \"{kind}\"\ndisplay_name = \"Chat\"\nversion = \"1\"\nmin_engine = 54\n\
                     [structured]\nacp = {{ argv = [{fake:?}, {args}] }}\n\
                     [sessions]\nformat = \"document\"\nglob = \"{{config_dir}}/projects/*/acp-sessions/sess_*.json\"\n\
                     config_dir = \"{{home}}/.acp-{name}\"\nid = \"id\"\ncwd = \"cwd\"\ntime = \"createdAt\"\ntitle_at = \"title\"\n"
                ),
            )
            .unwrap();
        }
        fake_agent_bin::hide_installed_host(&root, &root.join("manifests"));
        let _ = std::fs::remove_dir_all(home.join(format!(".acp-{name}")));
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
        let node = Node::start(&NodeConfig {
            resume_all: false,
            node_id: NODE.into(),
            socket: root.join("n.sock"),
            data_dir: root.join("data"),
            worktree_root: root.join("worktrees"),
            manifests_dir: fake_agent_bin::guarded_manifests(root.join("manifests")),
            projects: vec![],
            limits: NodeLimits::default(),
        })
        .unwrap();
        Some(Self {
            root,
            folder,
            node: Some(node),
            key,
        })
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

    /// A conversation `id` kept as the ACP server keeps it: one JSON object without a final newline, its history last.
    fn conversation(name: &str, id: &str, cwd: &str, title: &str) {
        let dir = private_home::init().join(format!(".acp-{name}/projects/work-1/acp-sessions"));
        std::fs::create_dir_all(&dir).unwrap();
        // In the writer's own order (a `json!` object would sort its keys and put `history` before `id`).
        let q = |v: &str| serde_json::Value::from(v).to_string();
        let doc = format!(
            r#"{{"id":{},"cwd":{},"modeId":"build","configOptions":{{"cwd":"/elsewhere"}},"createdAt":"2026-12-22T10:00:00Z","updatedAt":"2026-12-22T11:00:00Z","title":{},"history":[{{"role":"user","content":{}}}]}}"#,
            q(id),
            q(cwd),
            q(title),
            q(title)
        );
        std::fs::write(dir.join(format!("{id}.json")), doc).unwrap();
    }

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

    fn sessions(&self, kind: &str, path: &str) -> Vec<v1::NativeSession> {
        let authorization = Some(self.sign(|nonce, expires| {
            agora_node::directory::signed_message(
                NODE, "sessions", path, kind, "", false, false, nonce, expires,
            )
        }));
        match self
            .client()
            .call(Cmd::AgentSessions(v1::AgentSessions {
                kind: kind.into(),
                path: path.into(),
                authorization,
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::AgentSessions(r)) => r.sessions,
            other => panic!("{other:?}"),
        }
    }

    fn launch(
        &self,
        kind: &str,
        info: &v1::DirectoryInfo,
        session: &str,
    ) -> Result<String, v1::ErrorInfo> {
        let authorization = Some(self.sign(|nonce, expires| {
            agora_node::directory::launch_signed_message_v6(
                NODE,
                &info.path,
                kind,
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
        }));
        let ok = self
            .client()
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: kind.into(),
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

    fn agents(&self) -> usize {
        self.node
            .as_ref()
            .unwrap()
            .supervisor
            .lock()
            .unwrap()
            .list()
            .len()
    }
}

#[test]
fn a_picked_chat_conversation_is_loaded_as_it_was_or_not_started() {
    let Some(e) = Env::new("pick") else {
        return;
    };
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
    assert!(kinds.iter().find(|k| k.kind == "chat").unwrap().sessions);
    let info = e.inspect();
    Env::conversation("pick", SID, &info.path, "fix the login bug");
    Env::conversation(
        "pick",
        "sess_01ELSEWHEREELSEWHEREELSEW",
        "/elsewhere",
        "other",
    );

    // Only this folder's conversation, from the head of its file.
    let listed = e.sessions("chat", &info.path);
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].session_id, SID);
    assert_eq!(listed[0].title, "fix the login bug");

    // One the folder does not have is refused, and nothing starts in its place.
    let refused = e
        .launch("chat", &info, "sess_01ELSEWHEREELSEWHEREELSEW")
        .unwrap_err();
    assert_eq!(refused.code, "agent.session_not_found", "{refused:?}");
    assert_eq!(e.agents(), 0);

    // An agent that cannot load a conversation is refused, never given a new one.
    let refused = e.launch("noload", &info, SID).unwrap_err();
    assert_eq!(refused.code, "adapter.agent_refused", "{refused:?}");
    assert_eq!(e.agents(), 0, "nothing started");

    // The picked one is loaded under its own id, and the ledger marks it as picked.
    let agent = e.launch("chat", &info, SID).unwrap();
    let id = agora_core::AgentId::new(agent.clone());
    let session = e
        .node
        .as_ref()
        .unwrap()
        .supervisor
        .lock()
        .unwrap()
        .reported_session_of(&id);
    assert_eq!(session.as_deref(), Some(SID));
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

    // Now held: a second start of it is refused.
    let refused = e.launch("chat", &info, SID).unwrap_err();
    assert_eq!(refused.code, "agent.session_in_use", "{refused:?}");
}

/// ADR-0154 Amendment A, point 3: a picked conversation is reserved under the start lock while its agent loads it without the lock.
/// Two starts of one conversation at once (the load takes 1.5 s) make exactly one agent; the other is refused as in use. A load the
/// agent refuses gives the conversation back: it can be picked again at once.
#[test]
fn two_starts_of_one_conversation_at_once_make_one_agent() {
    let Some(e) = Env::new("race") else {
        return;
    };
    let info = e.inspect();
    Env::conversation("race", SID, &info.path, "one conversation");

    // A refused load holds nothing afterwards.
    let refused = e.launch("refuse", &info, SID).unwrap_err();
    assert_eq!(refused.code, "adapter.agent_refused", "{refused:?}");
    assert_eq!(e.agents(), 0);

    let (a, b) = std::thread::scope(|s| {
        let one = s.spawn(|| e.launch("slow", &info, SID));
        // The second press comes while the first is loading.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let two = s.spawn(|| e.launch("slow", &info, SID));
        (one.join().unwrap(), two.join().unwrap())
    });
    let started = [&a, &b].into_iter().filter(|r| r.is_ok()).count();
    assert_eq!(started, 1, "{a:?} {b:?}");
    let other = [a, b].into_iter().find_map(Result::err).unwrap();
    assert_eq!(other.code, "agent.session_in_use", "{other:?}");
    assert_eq!(e.agents(), 1);
}
