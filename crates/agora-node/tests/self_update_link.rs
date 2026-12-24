//! ADR-0166 step 3: a real node's hub link and a running updater's output lines. The node offers `agent.self_update.v1` under its
//! policy, sends the lines waiting in its event sink (`AGENT_SELF_UPDATE_OUTPUT`) only to a hub that agreed, and drops them for any
//! other. Driven by a fake hub over plain WebSocket.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agora_node::daemon::{Node, NodeConfig};
use agora_node::uplink_client::{spawn, HubLink};
use agora_protocol::frame::{kinds, STREAM_CONTROL, STREAM_EVENTS};
use agora_protocol::v1;
use agora_protocol::Frame;
use prost::Message;

const CAP: &str = agora_protocol::handshake::AGENT_SELF_UPDATE_V1;

struct Env {
    dir: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn env(name: &str, policy: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("agora-su-link-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::create_dir_all(dir.join("manifests")).unwrap();
    std::fs::create_dir_all(dir.join("project")).unwrap();
    std::fs::write(dir.join("data").join("policy"), policy).unwrap();
    Env { dir }
}

fn node(e: &Env) -> Node {
    Node::start(&NodeConfig {
        resume_all: false,
        node_id: "laptop".into(),
        socket: e.dir.join("c.sock"),
        data_dir: e.dir.join("data"),
        worktree_root: e.dir.join("wt"),
        manifests_dir: fake_agent_bin::guarded_manifests(e.dir.join("manifests")),
        projects: vec![e.dir.join("project")],
        limits: Default::default(),
    })
    .expect("start node")
}

fn frame(stream_id: u32, kind: u8, payload: Vec<u8>) -> Frame {
    Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    }
}

fn line(seq: u64) -> v1::AgentSelfUpdateOutput {
    v1::AgentSelfUpdateOutput {
        update_id: "su-1-0".into(),
        node_id: "laptop".into(),
        seq,
        stderr: false,
        line: format!("line {seq}"),
        cut: false,
    }
}

/// Plays a hub that agrees on `agreed`: reads the node's `Hello`, welcomes it, then, once the link is up, has `lines` lines put in
/// the node's sink and collects what comes for a while. Returns whether the node offered the capability, and the lines it sent.
fn hub(e: &Env, agreed: bool, lines: u64) -> (bool, Vec<v1::AgentSelfUpdateOutput>) {
    let n = node(e);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let l = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let port = l.local_addr().unwrap().port();
    let uplink = spawn(
        Arc::clone(&n.events),
        HubLink {
            shared: None,
            mesh_out: None,
            url: format!("ws://127.0.0.1:{port}"),
            ca_pem: String::new(),
            cert_pem: String::new(),
            key_pem: String::new(),
            commands: None,
            grants: Some(Arc::clone(&n.grants)),
            mesh: None,
            devices: None,
            state_dir: Some(e.dir.join("data")),
            certs: None,
            spawner: None,
            holder_confined: None,
        },
    )
    .unwrap();
    let events = Arc::clone(&n.events);
    let out = rt.block_on(async move {
        let (s, _) = l.accept().await.unwrap();
        let mut c = agora_protocol::ws::accept(s).await.unwrap();
        let hello = c.recv().await.unwrap().unwrap();
        assert_eq!(hello.kind, kinds::HELLO);
        let offered = v1::Hello::decode(hello.payload.as_slice())
            .unwrap()
            .capabilities
            .iter()
            .any(|c| c == CAP);
        let welcome = v1::Welcome {
            chosen_generation: 1,
            capabilities: if agreed { vec![CAP.into()] } else { Vec::new() },
            ..Default::default()
        };
        c.send(&frame(
            STREAM_CONTROL,
            kinds::WELCOME,
            welcome.encode_to_vec(),
        ))
        .await
        .unwrap();
        loop {
            let f = c.recv().await.unwrap().unwrap();
            if f.kind == kinds::RESUME {
                break;
            }
        }
        let ok = v1::ResumeOk { from_seq: 1 };
        c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()))
            .await
            .unwrap();
        // The updater's reader threads push as they read; the link takes them on its own loop.
        for seq in 1..=lines {
            events.self_update_lines().push(line(seq));
        }
        let mut got = Vec::new();
        let until = tokio::time::Instant::now() + Duration::from_secs(3);
        while tokio::time::Instant::now() < until {
            match tokio::time::timeout(Duration::from_millis(200), c.recv()).await {
                Ok(Ok(Some(f)))
                    if (f.stream_id, f.kind)
                        == (STREAM_EVENTS, kinds::AGENT_SELF_UPDATE_OUTPUT) =>
                {
                    got.push(v1::AgentSelfUpdateOutput::decode(f.payload.as_slice()).unwrap());
                    if got.len() as u64 == lines {
                        break;
                    }
                }
                Ok(Ok(Some(f))) if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PING) => {
                    let _ = c.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload)).await;
                }
                Ok(Ok(Some(_))) | Err(_) => {}
                Ok(Ok(None)) | Ok(Err(_)) => break,
            }
        }
        (offered, got)
    });
    drop(uplink);
    out
}

#[test]
fn a_hub_that_agreed_gets_the_lines_in_order() {
    let e = env("agreed", "");
    let (offered, got) = hub(&e, true, 100);
    assert!(
        offered,
        "the node offers the capability under its default policy"
    );
    assert_eq!(
        got.iter().map(|l| l.seq).collect::<Vec<_>>(),
        (1..=100).collect::<Vec<_>>()
    );
}

#[test]
fn a_hub_that_did_not_agree_gets_none_and_the_lines_are_dropped() {
    let e = env("not-agreed", "");
    let (offered, got) = hub(&e, false, 10);
    assert!(offered);
    assert!(got.is_empty(), "{got:?}");
}

#[test]
fn a_node_whose_policy_is_off_does_not_offer_it() {
    let e = env("off", "agents.self_update = off\n");
    let (offered, _) = hub(&e, false, 0);
    assert!(!offered);
}
