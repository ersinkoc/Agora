//! A changed policy line reaches the hub without a restart: the node's offers (`PolicyOffers`) are fixed at each dial, so a node
//! that sees them change on a link that has been up a while dials again, and the new `Hello` says the new offers.
//! Driven by a fake hub over plain WebSocket.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agora_node::daemon::{Node, NodeConfig};
use agora_node::uplink_client::{set_offers_steady_for_test, spawn, HubLink};
use agora_protocol::frame::{kinds, STREAM_CONTROL};
use agora_protocol::v1;
use agora_protocol::Frame;
use prost::Message;

const FLOW_GIVE: &str = agora_protocol::handshake::FLOW_GIVE_V1;

struct Env {
    dir: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn env(name: &str, policy: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("agora-offers-{}-{name}", std::process::id()));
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

fn frame(kind: u8, payload: Vec<u8>) -> Frame {
    Frame {
        stream_id: STREAM_CONTROL,
        kind,
        seq: None,
        payload,
    }
}

type Conn = agora_protocol::ws::Conn<tokio::net::TcpStream>;

/// Takes one connection, welcomes it, and returns it with whether its `Hello` offered `flow.give.v1`. A connection that is not a
/// WebSocket is passed over: the fake hub listens on a loopback port anything on the machine may try (a TLS hello was seen there under
/// load, t-11732), and only the node's dial is the one the test waits for.
async fn take(l: &tokio::net::TcpListener) -> (Conn, bool) {
    // Bounded as a whole, so a node that never dials fails here rather than at the runner's own limit.
    let mut c = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let (s, _) = l.accept().await.unwrap();
            // Bounded, so a connection that says nothing does not hold the listener.
            if let Ok(Ok(c)) =
                tokio::time::timeout(Duration::from_secs(5), agora_protocol::ws::accept(s)).await
            {
                break c;
            }
        }
    })
    .await
    .expect("the node dials the fake hub within 30 s");
    let hello = c.recv().await.unwrap().unwrap();
    assert_eq!(hello.kind, kinds::HELLO);
    let offered = v1::Hello::decode(hello.payload.as_slice())
        .unwrap()
        .capabilities
        .iter()
        .any(|c| c == FLOW_GIVE);
    let welcome = v1::Welcome {
        chosen_generation: 1,
        ..Default::default()
    };
    c.send(&frame(kinds::WELCOME, welcome.encode_to_vec()))
        .await
        .unwrap();
    loop {
        let f = c.recv().await.unwrap().unwrap();
        if f.kind == kinds::RESUME {
            break;
        }
    }
    let ok = v1::ResumeOk { from_seq: 1 };
    c.send(&frame(kinds::RESUME_OK, ok.encode_to_vec()))
        .await
        .unwrap();
    (c, offered)
}

/// Answers the node's pings on `c` for `wait`, and says whether the node ended the connection meanwhile.
async fn watch(c: &mut Conn, wait: Duration) -> bool {
    let until = tokio::time::Instant::now() + wait;
    while tokio::time::Instant::now() < until {
        match tokio::time::timeout(Duration::from_millis(200), c.recv()).await {
            Ok(Ok(Some(f))) if f.kind == kinds::PING => {
                let _ = c.send(&frame(kinds::PONG, f.payload)).await;
            }
            Ok(Ok(Some(_))) | Err(_) => {}
            Ok(Ok(None)) | Ok(Err(_)) => return true,
        }
    }
    false
}

fn link(e: &Env, n: &Node, port: u16) -> HubLink {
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
    }
}

/// The policy file gets `flow = give` while the link is up: within a short while the node dials again and its `Hello` offers
/// `flow.give.v1`, with no restart and no new link made by anyone else.
#[test]
fn a_changed_policy_line_is_offered_on_a_new_dial_without_a_restart() {
    set_offers_steady_for_test(Duration::from_secs(1));
    let e = env("flow-give", "");
    let n = node(&e);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let l = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let port = l.local_addr().unwrap().port();
    let uplink = spawn(Arc::clone(&n.events), link(&e, &n, port)).unwrap();
    let policy = e.dir.join("data").join("policy");
    let (first, second) = rt.block_on(async {
        let (mut c, offered) = take(&l).await;
        assert!(!offered, "the policy is off at the first dial");
        std::fs::write(&policy, "flow = give\n").unwrap();
        // The node ends the old connection and dials again; the hub sees the new offer in the new `Hello`.
        let ended = watch(&mut c, Duration::from_secs(20)).await;
        let next = tokio::time::timeout(Duration::from_secs(20), take(&l)).await;
        (ended, next.map(|(_, offered)| offered))
    });
    drop(uplink);
    assert!(
        first,
        "the node ended the connection whose offers were out of date"
    );
    assert_eq!(second.ok(), Some(true), "the new dial offers flow.give.v1");
}

/// The same policy again (a file written without a change to what is offered) never costs a redial.
#[test]
fn a_policy_file_written_without_a_change_does_not_redial() {
    set_offers_steady_for_test(Duration::from_secs(1));
    let e = env("same", "flow = give\n");
    let n = node(&e);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let l = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let port = l.local_addr().unwrap().port();
    let uplink = spawn(Arc::clone(&n.events), link(&e, &n, port)).unwrap();
    let policy = e.dir.join("data").join("policy");
    let ended = rt.block_on(async {
        let (mut c, offered) = take(&l).await;
        assert!(offered);
        std::fs::write(&policy, "# a comment\nflow = give\n").unwrap();
        watch(&mut c, Duration::from_secs(8)).await
    });
    drop(uplink);
    assert!(!ended, "nothing offered changed, so the link stays");
}
