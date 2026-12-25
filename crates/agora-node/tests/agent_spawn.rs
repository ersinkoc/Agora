//! ADR-0057: an agent starts and follows helpers through its mesh tools, only with the user's signed decision. A real node and fake
//! processes; no accounts, tokens or real coding agents.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
// Only the Unix test kills a helper with `kill`.
#[cfg(unix)]
use std::process::Command;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_node::approvals::{start_signed_message, Pending, START_ACTION};
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_platform::LocalStream;
use agora_protocol::v1::event::Body;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::{json, Value};

const NODE: &str = "node-spawn";
const DEVICE: &str = "dev-1";

fn fake() -> String {
    fake_agent_bin::path()
}

struct Env {
    root: PathBuf,
    folder: PathBuf,
    key: EcdsaKeyPair,
    node: Option<Node>,
}

impl Env {
    fn new(name: &str) -> Self {
        Self::with_secret(name, None)
    }

    /// [`Self::new`] on a node that holds `secret` in its store (#1147).
    fn with_secret(name: &str, secret: Option<&str>) -> Self {
        let root = std::env::temp_dir().join(format!("spawn-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        if let Some(v) = secret {
            agora_node::credentials::SecretStore::in_data(&root.join("data"))
                .set("TOKEN", &agora_node::credentials::Secret::new(v).unwrap())
                .unwrap();
        }
        let folder = root.join("work");
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        // `probe` stays up reading its input; `screen` shows a line and holds it.
        let launch = serde_json::to_string(&vec![
            fake(),
            "--probe-directory".into(),
            root.join("probe-{pid}.json").to_string_lossy().into_owned(),
            // ADR-0158: the test speaks on its mesh socket through this relay, from inside the agent's own process tree.
            "--relay".into(),
        ])
        .unwrap();
        std::fs::write(
            root.join("manifests/probe.toml"),
            // An agent (it has a mesh section), so a grant may cover it; `screen` is a plain terminal program, which no grant covers.
            // ADR-0059: it declares an option that skips permissions; a helper must never get it.
            format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 3\n[process]\nlaunch = {launch}\n[[launch.option]]\nid = \"skip-permissions\"\nlabel = \"option-skip-permissions\"\nargs = [\"--fake-skip-permissions\"]\nskips_permissions = true\n[[launch.setting]]\nid = \"model\"\nlabel = \"setting-model\"\nargs = [\"--fake-model\", \"{{value}}\"]\n[[launch.setting]]\nid = \"effort\"\nlabel = \"setting-effort\"\nargs = [\"--fake-effort\", \"{{value}}\"]\nvalues = [\"low\", \"high\"]\n[mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n[[typed]]\nid = \"t\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = \"^> \"\nall = [{{ contains = \"PROBE-FOOTER\" }}]\n"),
        )
        .unwrap();
        std::fs::write(
            root.join("screen.toml"),
            "[[frame]]\ntext = \"HELLO-HELPER\\n> \"\ndelay_ms = 120000\n",
        )
        .unwrap();
        let screen = serde_json::to_string(&vec![
            fake(),
            "--script".into(),
            root.join("screen.toml").to_string_lossy().into_owned(),
        ])
        .unwrap();
        std::fs::write(
            root.join("manifests/screen.toml"),
            format!("kind = \"screen\"\ndisplay_name = \"Screen\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {screen}\n"),
        )
        .unwrap();
        // t-15390: `slow` draws its empty box and reads nothing for its first seconds, as a program that still loads its tools; `flush`
        // throws away the first thing it is sent.
        let rule = |table: &str, regex: &str| {
            format!("[[{table}]]\nid = \"{table}\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '{regex}'\nall = [{{ contains = \"BOOT-FOOTER\" }}]\n")
        };
        for mode in ["slow", "flush", "cut"] {
            let launch = serde_json::to_string(&[
                fake(),
                "--late-dialog".into(),
                mode.into(),
                root.join(format!("{mode}.keys"))
                    .to_string_lossy()
                    .into_owned(),
            ])
            .unwrap();
            std::fs::write(
                root.join(format!("manifests/{mode}.toml")),
                format!(
                    "kind = \"{mode}\"\ndisplay_name = \"{mode}\"\nversion = \"1\"\nmin_engine = 1\ninput_box = '^>[^\\S\\n]*([^\\n]*?)[^\\S\\n]*$'\n{}{}{}[process]\nlaunch = {launch}\n",
                    rule("rules", "^>"),
                    rule("ready", "^>[^\\S\\n]*$"),
                    rule("typed", "^>[^\\S\\n]+\\S"),
                ),
            )
            .unwrap();
        }
        // A structured agent: the fake L3 adapter (ACP agents go through the same adapter path, `agora acp-bridge`).
        std::fs::write(
            root.join("manifests/adapter.toml"),
            format!("kind = \"adapter\"\ndisplay_name = \"Adapter\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--relay-session\"]\n", fake()),
        )
        .unwrap();
        // The same adapter reporting its modes and config right after its start (`--modes`), as an ACP agent does.
        std::fs::write(
            root.join("manifests/modal.toml"),
            format!("kind = \"modal\"\ndisplay_name = \"Modal\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--modes\"]\n", fake()),
        )
        .unwrap();
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        let hex: String = key
            .public_key()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        std::fs::write(
            root.join("data/trusted-devices"),
            format!("{DEVICE} {hex}\n"),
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
        Self {
            root,
            folder,
            key,
            node: Some(node),
        }
    }

    fn node(&self) -> &Node {
        self.node.as_ref().unwrap()
    }

    /// The node stops and starts again on the same data folder (its agents interrupted, its ledger kept).
    fn restart(&mut self) {
        self.node = None;
        self.node = Some(
            Node::start(&NodeConfig {
                resume_all: false,
                node_id: NODE.into(),
                socket: self.root.join("n.sock"),
                data_dir: self.root.join("data"),
                worktree_root: self.root.join("worktrees"),
                manifests_dir: fake_agent_bin::guarded_manifests(self.root.join("manifests")),
                projects: vec![],
                limits: NodeLimits::default(),
            })
            .unwrap(),
        );
    }

    fn client(&self) -> Client {
        Client::connect(self.node().socket().unwrap()).unwrap()
    }

    /// A user-started agent in `folder`.
    fn launch(&self, folder: &Path, kind: &str) -> String {
        self.launch_with(folder, kind, &[])
    }

    /// [`Self::launch`] with launch options (ADR-0059).
    fn launch_with(&self, folder: &Path, kind: &str, options: &[&str]) -> String {
        let mut c = self.client();
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: folder.to_string_lossy().into_owned(),
                create_project_id: false,
                authorization: None,
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        };
        match c
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: kind.into(),
                launch_options: options
                    .iter()
                    .map(|o| o.trim_end_matches('!').to_string())
                    .collect(),
                // `id!` in these tests: the user confirmed it (a separate signed list, never part of the id).
                confirmed_launch_options: options
                    .iter()
                    .filter_map(|o| o.strip_suffix('!').map(str::to_string))
                    .collect(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::AgentLaunch(r)) => {
                if kind == "probe" {
                    self.wait_running(&r.agent_id);
                }
                r.agent_id
            }
            other => panic!("{other:?}"),
        }
    }

    /// Waits, up to 60 s, until the probe `agent` runs. A start through `systemd-run --user --scope` can fail at once when the user
    /// manager stumbles (as in hub_link's shared-board scene, 6f40e075b); the supervisor starts it again moments later under the same
    /// id, and until then the agent is not running: a start it asks for is refused at once, and a decision on one it asked before is
    /// answered `agent.not_found` (`a_decision_handled_as_the_node_stops_starts_no_helper`, CI on b6305592). A running probe wrote its
    /// `probe-<pid>.json` as its top process (the scope's start runs it in place, so the pid is its own); a start that failed in
    /// systemd-run never ran it.
    fn wait_running(&self, agent: &str) {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let pid = self
                .node()
                .supervisor
                .lock()
                .unwrap()
                .agent_pids()
                .into_iter()
                .find(|(id, _)| id.as_str() == agent)
                .map(|(_, pid)| pid);
            if pid.is_some_and(|pid| {
                self.root.join(format!("probe-{pid}.json")).exists()
                    && agora_platform::process_exists(pid)
            }) {
                return;
            }
            assert!(
                Instant::now() < end,
                "{agent} never ran (its process: {pid:?})"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The agent's mesh tools, through the fake agent's relay (ADR-0158: the node serves the socket to the agent's own processes only).
    fn mcp(&self, agent: &str) -> Mcp {
        Mcp::connect(&relay(&self.node().mesh.socket_path(&AgentId::new(agent))))
    }

    /// The `agent.start` request `agent` is waiting on. It is awaited for up to 30 s. With 10 s, a busy Windows machine running this
    /// file's tests in parallel (each with its own node and agents) missed the request: 13 of 14 tests failed here on main, and 2
    /// of 11 at v0.3.37. Each test passed alone (about 22-28 s) and the whole file passed single-threaded (#1150, 2026-11-25).
    ///
    /// Only once the node has announced it (`approval_requested`), as a person sees it. The approval queue lists a request a moment
    /// before the spawner files and announces it; a decision taken in between waits for the filing (#1150, see
    /// `a_decision_as_the_request_is_made_finds_it_and_frees_the_caller`; Windows CI hit that window in
    /// `a_decision_handled_as_the_node_stops_starts_no_helper` before the fix).
    fn request_of(&self, agent: &str) -> Pending {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let announced = |id: &str| {
                self.node().events.events_after(0).iter().any(|ev| {
                    matches!(&ev.body, Some(Body::ApprovalRequested(a)) if a.approval_id == id)
                })
            };
            if let Some(p) = self
                .node()
                .approvals
                .waiting()
                .into_iter()
                .find(|p| p.agent_id == agent && p.action == START_ACTION && announced(&p.id))
            {
                return p;
            }
            assert!(Instant::now() < end, "no start request from {agent}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.key
            .sign(&SystemRandom::new(), message)
            .unwrap()
            .as_ref()
            .to_vec()
    }

    /// The user's decision, signed over the request as it was announced.
    fn decide(
        &self,
        p: &Pending,
        approved: bool,
        grant: u32,
        nested: bool,
    ) -> Result<v1::CommandOk, v1::ErrorInfo> {
        let sig = self.sign(&start_signed_message(
            NODE, &p.id, approved, grant, nested, &p.detail,
        ));
        self.resolve(p, approved, grant, nested, sig)
    }

    fn resolve(
        &self,
        p: &Pending,
        approved: bool,
        grant: u32,
        nested: bool,
        signature: Vec<u8>,
    ) -> Result<v1::CommandOk, v1::ErrorInfo> {
        self.client()
            .call(Cmd::ApprovalResolve(v1::ApprovalResolve {
                approval_id: p.id.clone(),
                approved,
                signer_device_id: DEVICE.into(),
                signature,
                helper_grant: grant,
                helpers_may_start: nested,
                ..Default::default()
            }))
            .unwrap()
    }

    fn running(&self, agent: &str) -> bool {
        self.node()
            .supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id.as_str() == agent && v.running)
    }

    fn stop(&self, agent: &str, helpers: bool) {
        self.client()
            .call(Cmd::AgentStop(v1::AgentStop {
                agent_id: agent.into(),
                stop_helpers: helpers,
            }))
            .unwrap()
            .unwrap();
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        self.node.take();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct Mcp {
    writer: LocalStream,
    reader: BufReader<LocalStream>,
    next: u64,
}

/// ADR-0158: the fake agent's relay socket for the agent socket `socket` (`--relay`, crates/agora-fake-agent/src/relay.rs): the same file
/// name in `r` beside the socket's folder.
fn relay(socket: &Path) -> PathBuf {
    let name = socket.file_name().unwrap();
    socket
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("r")
        .join(name)
}

impl Mcp {
    /// Connects to `path`, waiting up to 20 s for it (a relay opens once its agent has started).
    fn connect(path: &Path) -> Self {
        let end = Instant::now() + Duration::from_secs(20);
        let writer = loop {
            match agora_platform::local_connect(path) {
                Ok(w) => break w,
                Err(e) => {
                    assert!(Instant::now() < end, "{}: {e}", path.display());
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let reader = BufReader::new(writer.try_clone().unwrap());
        reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let mut m = Self {
            writer,
            reader,
            next: 0,
        };
        let id = m.send("initialize", json!({}));
        assert_eq!(m.reply()["id"], id);
        m
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        writeln!(
            self.writer,
            "{}",
            json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params})
        )
        .unwrap();
        self.next
    }

    fn call(&mut self, tool: &str, args: Value) -> u64 {
        self.send("tools/call", json!({"name": tool, "arguments": args}))
    }

    fn reply(&mut self) -> Value {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// The parsed text of a tool result and whether it is an error.
    fn result(&mut self, id: u64) -> (Value, bool) {
        let r = self.reply();
        assert_eq!(r["id"], id, "{r}");
        let text = r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        (
            serde_json::from_str(&text).unwrap(),
            r["result"]["isError"] == true,
        )
    }

    fn error_code(&mut self, id: u64) -> String {
        let (v, is_error) = self.result(id);
        assert!(is_error, "{v}");
        v["error"]["code"].as_str().unwrap().to_string()
    }
}

fn supported() -> bool {
    agora_platform::PTY_SUPPORTED && agora_platform::LOCAL_SOCKETS_SUPPORTED
}

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_start_waits_for_the_signed_decision_and_shows_the_whole_request() {
    if !supported() {
        return;
    }
    let e = Env::new("approve");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let list = m.send("tools/list", json!({}));
    let tools = m.reply();
    assert_eq!(tools["id"], list);
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for t in ["agent_start", "agent_wait", "agent_output"] {
        assert!(names.contains(&t), "{t} is not listed");
    }
    let prompt = "Write the tests for src/parser.rs.\nKeep them small.";
    let call = m.call("agent_start", json!({"kind": "screen", "prompt": prompt}));
    let p = e.request_of(&parent);
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(detail["kind"], "screen");
    assert_eq!(detail["prompt"], prompt, "the prompt is shown in full");
    assert_eq!(detail["agent"], parent.as_str());
    assert_eq!(detail["node"], NODE);
    assert_eq!(detail["inside"], true);
    assert_eq!(
        Path::new(detail["folder"].as_str().unwrap()),
        agora_platform::canonicalize_plain(&e.folder).unwrap()
    );
    assert!(
        e.node().supervisor.lock().unwrap().list().len() == 1,
        "nothing starts before the decision"
    );

    // The ADR-0028 message does not decide a start, nor does a decision over a different request (a hub that swapped the prompt).
    let plain = e.sign(&agora_node::approvals::signed_message(NODE, &p.id, true));
    assert_eq!(
        e.resolve(&p, true, 0, false, plain).unwrap_err().code,
        "approval.signature_invalid"
    );
    let swapped = e.sign(&start_signed_message(
        NODE,
        &p.id,
        true,
        0,
        false,
        &p.detail.replace("parser", "secrets"),
    ));
    assert_eq!(
        e.resolve(&p, true, 0, false, swapped).unwrap_err().code,
        "approval.signature_invalid"
    );
    // A grant the user did not sign is not accepted either.
    let without_grant = e.sign(&start_signed_message(
        NODE, &p.id, true, 0, false, &p.detail,
    ));
    assert_eq!(
        e.resolve(&p, true, 3, false, without_grant)
            .unwrap_err()
            .code,
        "approval.signature_invalid"
    );

    e.decide(&p, true, 0, false).unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let helper = v["agent_id"].as_str().unwrap().to_string();
    assert!(e.running(&helper));
    // The tree: the helper's AgentStarted names its parent, and the decision is recorded.
    let events = e.node().events.events_after(0);
    assert!(events.iter().any(|ev| matches!(&ev.body, Some(Body::AgentStarted(s)) if s.agent_id == helper && s.parent_agent_id == parent)));
    assert!(events.iter().any(|ev| matches!(&ev.body, Some(Body::ApprovalResolved(r)) if r.approval_id == p.id && r.approved && r.signer_device_id == DEVICE)));

    // Output: the bottom of its screen, then its first prompt typed into it.
    wait_until("helper screen", || {
        let id = m.call("agent_output", json!({"agent_id": helper}));
        let (v, _) = m.result(id);
        v["lines"].as_array().is_some_and(|l| {
            l.iter()
                .any(|x| x.as_str().is_some_and(|s| s.contains("HELLO-HELPER")))
        })
    });

    // Waiting: a state it does not reach times out; once stopped, the wait ends with `exited`.
    let w = m.call(
        "agent_wait",
        json!({"agent_id": helper, "state": "blocked", "timeout_s": 0.3}),
    );
    assert_eq!(m.error_code(w), "mesh.timeout");
    let w = m.call(
        "agent_wait",
        json!({"agent_id": helper, "state": "done", "timeout_s": 20}),
    );
    e.stop(&helper, false);
    let (v, is_error) = m.result(w);
    assert!(!is_error && v["state"] == "exited", "{v}");
}

/// t-15390: a helper that draws its box and reads nothing for its first seconds, or throws away the first thing it is sent, still gets
/// the first prompt it was started with, whole and with its Enter; nobody has to write to it again.
#[test]
fn a_helper_that_still_loads_begins_on_its_first_prompt() {
    if !supported() {
        return;
    }
    for mode in ["slow", "flush", "cut"] {
        let e = Env::new(mode);
        let parent = e.launch(&e.folder, "probe");
        let mut m = e.mcp(&parent);
        let call = m.call(
            "agent_start",
            json!({"kind": mode, "prompt": "write the tests"}),
        );
        let p = e.request_of(&parent);
        e.decide(&p, true, 0, false).unwrap();
        let (v, is_error) = m.result(call);
        assert!(!is_error, "{v}");
        let took =
            || std::fs::read_to_string(e.root.join(format!("{mode}.keys"))).unwrap_or_default();
        let end = Instant::now() + Duration::from_secs(45);
        while !took().ends_with("box typed \n") {
            assert!(Instant::now() < end, "{mode}: no Enter: {}", took());
            std::thread::sleep(Duration::from_millis(50));
        }
        let whole: String = took()
            .lines()
            .filter_map(|l| {
                l.strip_prefix("box paste ")
                    .or(l.strip_prefix("box typed "))
            })
            .collect();
        assert_eq!(whole, "write the tests", "{mode}: {}", took());
    }
}

#[test]
fn a_refusal_a_grant_and_the_limits() {
    if !supported() {
        return;
    }
    let e = Env::new("grant");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);

    // Refused by the user.
    let call = m.call("agent_start", json!({"kind": "probe", "prompt": "a"}));
    let p = e.request_of(&parent);
    // One request waits for the user at a time.
    let second = m.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(m.error_code(second), "mesh.helper_limit");
    e.decide(&p, false, 0, false).unwrap();
    assert_eq!(m.error_code(call), "mesh.start_denied");

    // Approved with a grant for three: the next two of the same kind in the same folder start without asking.
    let call = m.call("agent_start", json!({"kind": "probe", "prompt": "b"}));
    let p = e.request_of(&parent);
    e.decide(&p, true, 3, false).unwrap();
    let (v, _) = m.result(call);
    let first = v["agent_id"].as_str().unwrap().to_string();
    let grants = e.node().grants.list(0);
    let g = grants
        .iter()
        .find(|g| g.grant_id == p.id)
        .expect("the grant is listed");
    assert_eq!(
        (g.kind.as_str(), g.remaining, g.scope.clone()),
        ("probe", 2, format!("agent:{parent}"))
    );
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "folder": e.folder.join("sub").to_string_lossy()}),
    );
    // A subfolder is another folder for the grant: it asks.
    let q = e.request_of(&parent);
    assert_eq!(
        serde_json::from_str::<Value>(&q.detail).unwrap()["inside"],
        true
    );
    e.decide(&q, true, 0, false).unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let (v, is_error) = m.result(call);
    assert!(!is_error, "the grant covers it: {v}");
    // Three helpers run: the fourth is refused before anyone is asked, even under the grant, and that is recorded.
    let call = m.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(m.error_code(call), "mesh.helper_limit");
    assert!(e.node().events.events_after(0).iter().any(|ev| matches!(&ev.body, Some(Body::AgentStartRefused(r)) if r.agent_id == parent && r.code == "mesh.helper_limit")));

    // A helper cannot start helpers by default.
    let mut h = e.mcp(&first);
    let call = h.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(h.error_code(call), "mesh.helper_limit");
    // Another agent cannot follow or read someone else's helper.
    let stranger = e.launch(&e.folder, "probe");
    let mut s = e.mcp(&stranger);
    let call = s.call("agent_output", json!({"agent_id": first}));
    assert_eq!(s.error_code(call), "agent.not_found");
    let call = s.call("agent_wait", json!({"agent_id": first, "state": "exited"}));
    assert_eq!(s.error_code(call), "agent.not_found");

    // Rate: six attempts a minute, refused ones included; the seventh is refused as too fast.
    let _asking = s.call("agent_start", json!({"kind": "probe"}));
    e.request_of(&stranger);
    for _ in 0..5 {
        let c = s.call("agent_start", json!({"kind": "probe"}));
        assert_eq!(s.error_code(c), "mesh.helper_limit");
    }
    let c = s.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(s.error_code(c), "mesh.rate_limited");
    let c = s.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(s.error_code(c), "mesh.rate_limited");
    // A looping agent does not fill the log: one rate refusal on record per minute.
    let rate_records = e
        .node()
        .events
        .events_after(0)
        .iter()
        .filter(|ev| matches!(&ev.body, Some(Body::AgentStartRefused(r)) if r.agent_id == stranger && r.code == "mesh.rate_limited"))
        .count();
    assert_eq!(rate_records, 1);

    // Stopping the parent with its helpers stops them, and its grant ends with it.
    let helpers: Vec<String> = e
        .node()
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .filter(|v| v.parent.as_ref().is_some_and(|p| p.as_str() == parent) && v.running)
        .map(|v| v.id.as_str().to_string())
        .collect();
    assert_eq!(helpers.len(), 3);
    e.stop(&parent, true);
    for h in &helpers {
        assert!(!e.running(h), "{h} still runs");
    }
    assert!(e.node().approvals.helper_grants().is_empty());
}

/// The project the node gives `folder` (as a start in it would have).
fn project_of(e: &Env, folder: &Path) -> String {
    match e
        .client()
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: folder.to_string_lossy().into_owned(),
            create_project_id: false,
            authorization: None,
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::DirectoryInfo(i)) => i.project_id,
        other => panic!("{other:?}"),
    }
}

/// ADR-0170 (t-5861): the owner's start grant for the project on this test's node, signed by the test's trusted device.
fn signed_grant(
    e: &Env,
    project: &str,
    folders: &[&Path],
    max_running: u32,
    who: &str,
    skip_permissions: bool,
) -> v1::StartGrant {
    signed_grant_of(
        e,
        project,
        folders,
        max_running,
        who,
        skip_permissions,
        &["probe"],
    )
}

/// [`signed_grant`] for these `kinds`.
fn signed_grant_of(
    e: &Env,
    project: &str,
    folders: &[&Path],
    max_running: u32,
    who: &str,
    skip_permissions: bool,
    kinds: &[&str],
) -> v1::StartGrant {
    let now = wall_ms();
    let mut folders: Vec<String> = folders
        .iter()
        .map(|f| {
            std::fs::canonicalize(f)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    folders.sort();
    let mut g = v1::StartGrant {
        node_id: NODE.into(),
        project_id: project.into(),
        // A fresh id each time, as the owner's device makes one.
        grant_id: format!(
            "{:016x}{:016x}",
            now,
            u64::from_ne_bytes(
                ring::rand::generate::<[u8; 8]>(&SystemRandom::new())
                    .unwrap()
                    .expose()
            )
        ),
        who: vec![who.into()],
        kinds: kinds.iter().map(|k| k.to_string()).collect(),
        folders,
        skip_permissions,
        max_running,
        starts_per_hour: 20,
        quota_percent: 80,
        issued_at_ms: now,
        expires_at_ms: now + 3_600_000,
        signer_device_id: DEVICE.into(),
        signature: Vec::new(),
    };
    g.signature = e.sign(&agora_protocol::start_grant::message_of(&g));
    g
}

/// The test's device is one of the owner's own (ADR-0086 step 2), as `agora node trust` marks it: a start grant is the owner's.
fn mark_owner(e: &Env) {
    let key: String = e
        .key
        .public_key()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    std::fs::write(
        e.root.join("data/trusted-devices.owners"),
        format!("{DEVICE} {key}\n"),
    )
    .unwrap();
}

/// ADR-0170 (t-5861): the owner's start grant for the project, kept in the node's data folder while the node is stopped, so the node
/// reads it back (and checks it again) when it starts.
fn keep_start_grant(
    e: &mut Env,
    project: &str,
    folders: &[&Path],
    max_running: u32,
    who: &str,
    skip_permissions: bool,
) -> String {
    keep_start_grant_of(
        e,
        project,
        folders,
        max_running,
        who,
        skip_permissions,
        &["probe"],
    )
}

/// [`keep_start_grant`] for these `kinds`.
fn keep_start_grant_of(
    e: &mut Env,
    project: &str,
    folders: &[&Path],
    max_running: u32,
    who: &str,
    skip_permissions: bool,
    kinds: &[&str],
) -> String {
    let now = wall_ms();
    let g = signed_grant_of(
        e,
        project,
        folders,
        max_running,
        who,
        skip_permissions,
        kinds,
    );
    let grant_id = g.grant_id.clone();
    e.node = None;
    mark_owner(e);
    let data = e.root.join("data");
    let ok = |_: &v1::StartGrant, _: u64| Ok::<(), agora_node::device_trust::OwnerRefusal>(());
    let (mut kept, dropped) = agora_node::start_grants::StartGrants::load(NODE, &data, now, &ok);
    assert!(dropped.is_empty());
    kept.set(g, now, &ok, &|_, _| true).unwrap();
    e.restart();
    grant_id
}

/// Pauses every agent at once (ADR-0210) and waits until all are stopped.
fn pause_all(e: &Env, id: &str) -> std::sync::Arc<agora_node::pause_run::PauseRun> {
    use agora_node::pause::{Pause, Phase};
    let run = std::sync::Arc::clone(e.node().supervisor.lock().unwrap().pauses());
    let ask = agora_node::pause_run::Ask {
        id: id.into(),
        scope: None,
        by: agora_node::pause_run::Person {
            id: "person:person-1".into(),
            name: "Owner".into(),
        },
        text: "save".into(),
        off_text: "go on".into(),
        go_on: false,
        wait: Duration::from_secs(600),
    };
    run.open(ask, Instant::now()).unwrap();
    wait_until("the agents seen", || run.rows(id).len() == 2);
    run.change(id, Pause::stop_now).unwrap();
    wait_until("the stop", || run.phase(id) == Some(Phase::Paused));
    run
}

/// ADR-0210: a helper an agent started is stopped before that agent, and comes back after it, as its helper still. One whose parent a
/// person stopped for good stays paused and says why.
#[test]
fn a_pause_stops_a_helper_before_its_parent_and_brings_it_back_after() {
    if !supported() {
        return;
    }
    let mut e = Env::new("pause-helper");
    let file = e.root.join("manifests/probe.toml");
    let mut manifest = std::fs::read_to_string(&file).unwrap();
    let launch = manifest.split("launch = ").nth(1).unwrap();
    let launch = launch.lines().next().unwrap().to_string();
    let mut argv: Vec<String> = serde_json::from_str(&launch).unwrap();
    argv.extend(["--resume".into(), "{session_id}".into()]);
    let argv = serde_json::to_string(&argv).unwrap();
    manifest.push_str(&format!(
        "[resume]\nargv = {argv}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n"
    ));
    std::fs::write(&file, manifest).unwrap();
    let folder = e.folder.clone();
    let project = project_of(&e, &folder);
    keep_start_grant(&mut e, &project, &[&folder], 2, "any", false);
    let parent = e.launch(&folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call("agent_start", json!({"kind": "probe", "prompt": "b"}));
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let helper = v["agent_id"].as_str().unwrap().to_string();
    e.wait_running(&helper);

    pause_all(&e, "p1");
    let entry = |e: &Env, id: &str| e.node().ledger.get(id).unwrap();
    assert_eq!(entry(&e, &helper).parent_agent_id, parent);
    let events = e.node().events.events_after(0).into_iter();
    let exits: Vec<String> = events
        .filter_map(|ev| match ev.body {
            Some(v1::event::Body::AgentExited(x)) => Some(x.agent_id),
            _ => None,
        })
        .collect();
    assert_eq!(exits, [helper.clone(), parent.clone()]);
    e.restart();
    let run = std::sync::Arc::clone(e.node().supervisor.lock().unwrap().pauses());
    assert_eq!(run.ask_resume("p1", None), Ok(true));
    wait_until("both back", || e.running(&parent) && e.running(&helper));
    assert_eq!(helpers_of(&e, &parent), 1);

    let run2 = pause_all(&e, "p2");
    e.stop(&parent, false);
    assert_eq!(run2.ask_resume("p2", None), Ok(true));
    let code = || entry(&e, &helper).paused().unwrap().code.clone();
    wait_until("the refusal", || !code().is_empty());
    assert_eq!(code(), "agent.parent_not_running");
    assert!(!e.running(&helper) && entry(&e, &helper).paused().is_some());
}

/// ADR-0170 (t-5861): under the owner's start grant an agent's start begins at once, with no card, inside the grant's folders, kinds
/// and limits; a helper it started may start one in turn; what the grant does not cover is refused with the grant's codes, never asked.
#[test]
fn a_start_grant_starts_agents_at_once_inside_its_bounds() {
    if !supported() {
        return;
    }
    let mut e = Env::new("start-grant");
    // A plain folder's subfolder is a project of its own, so every start here stays in the project's folder (the grant's folder rule
    // is `start_grants`' unit tests').
    let folder = e.folder.clone();
    let project = project_of(&e, &folder);
    // Two agents may run at once on the machine: the asker and one helper. The helper's own start then finds the machine full.
    let grant = keep_start_grant(&mut e, &project, &[&folder], 2, "any", false);
    let parent = e.launch(&folder, "probe");
    let mut m = e.mcp(&parent);

    // A kind the grant does not list: refused, and nobody is asked.
    let call = m.call("agent_start", json!({"kind": "screen"}));
    let (v, is_error) = m.result(call);
    assert!(is_error, "{v}");
    assert_eq!(v["error"]["code"], "agent.start_not_granted", "{v}");
    assert_eq!(v["error"]["params"]["reason"], "kind", "{v}");
    // An option that skips permissions, which this grant does not give.
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "options": ["skip-permissions"]}),
    );
    let (v, _) = m.result(call);
    assert_eq!(v["error"]["code"], "agent.start_not_granted", "{v}");
    assert_eq!(v["error"]["params"]["reason"], "option", "{v}");

    // Covered: started at once, no card; the reply says it does not skip permissions.
    let call = m.call("agent_start", json!({"kind": "probe", "prompt": "b"}));
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    assert_eq!(v["skips_permissions"], false, "{v}");
    let helper = v["agent_id"].as_str().unwrap().to_string();
    let started = started_events(&e)
        .into_iter()
        .find(|s| s.agent_id == helper)
        .expect("announced");
    assert_eq!(
        (
            started.parent_agent_id.as_str(),
            started.start_grant_id.as_str()
        ),
        (parent.as_str(), grant.as_str())
    );
    // t-5916: and the run that asked, as the asker's own announcement named it.
    let asker_run = started_events(&e)
        .into_iter()
        .find(|s| s.agent_id == parent)
        .expect("asker announced")
        .run_id;
    assert_eq!(asker_run.len(), 16);
    assert_eq!(started.parent_run_id, asker_run);
    // The same asker again at once: held back (the machine is full, and it started one less than 10 s ago).
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let (v, _) = m.result(call);
    assert_eq!(v["error"]["code"], "agent.start_quota", "{v}");

    // The helper may ask in turn (no depth or helper limit under a grant), and the machine's limit answers: two agents run.
    e.wait_running(&helper);
    let mut h = e.mcp(&helper);
    let call = h.call("agent_start", json!({"kind": "probe"}));
    let (v, _) = h.result(call);
    assert_eq!(v["error"]["code"], "agent.start_quota", "{v}");
    assert_eq!(v["error"]["params"]["limit"], "machine", "{v}");
    assert_eq!(v["error"]["params"]["retry_in_s"], "unknown", "{v}");
    // Refusals are on record with their codes; no card was ever raised.
    assert_eq!(refusals(&e, &parent, "agent.start_not_granted"), 2);
    assert_eq!(refusals(&e, &helper, "agent.start_quota"), 1);
    // t-5916: each with the param that decided it, as the asking agent received it.
    assert_eq!(
        refusal_details(&e, &parent, "agent.start_not_granted"),
        ["kind", "option"]
    );
    let held = refusal_details(&e, &parent, "agent.start_quota");
    assert!(held.len() == 1 && !held[0].is_empty(), "{held:?}");
    assert_eq!(
        refusal_details(&e, &helper, "agent.start_quota"),
        ["machine"]
    );
    assert!(e.node().approvals.waiting().is_empty());

    // A looping asker: six refused starts a minute (three so far), then it is answered as too fast without the grant being checked,
    // and that is on record once.
    for _ in 0..3 {
        let call = m.call("agent_start", json!({"kind": "screen"}));
        assert_eq!(m.error_code(call), "agent.start_not_granted");
    }
    for _ in 0..2 {
        let call = m.call("agent_start", json!({"kind": "screen"}));
        assert_eq!(m.error_code(call), "mesh.rate_limited");
    }
    assert_eq!(refusals(&e, &parent, "agent.start_not_granted"), 5);
    assert_eq!(refusals(&e, &parent, "mesh.rate_limited"), 1);
}

/// ADR-0170 decision 4: a grant that lets agents skip permissions starts the kind with its option that does, no card asked, and says
/// so; the machine's own policy still refuses it (`agent.start_policy`, naming the policy), exactly as it refuses an ordinary start.
#[test]
fn a_start_grant_that_skips_permissions_follows_the_machines_policy() {
    if !supported() {
        return;
    }
    let mut e = Env::new("start-grant-skip");
    let folder = e.folder.clone();
    let project = project_of(&e, &folder);
    keep_start_grant(&mut e, &project, &[&folder], 3, "any", true);
    let parent = e.launch(&folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call("agent_start", json!({"kind": "probe", "prompt": "go"}));
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    assert_eq!(v["skips_permissions"], true, "{v}");
    let helper = v["agent_id"].as_str().unwrap().to_string();
    e.wait_running(&helper);
    // Only the helper runs with the flag: the asker was started without it, and nothing was asked.
    let flagged = probe_args(&e.root)
        .iter()
        .filter(|a| a.iter().any(|x| x == "--fake-skip-permissions"))
        .count();
    assert_eq!(flagged, 1);
    assert!(e.node().approvals.waiting().is_empty());
    let view = e
        .node()
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id.as_str() == helper)
        .unwrap();
    assert!(view.skips_permissions);

    // The owner's policy forbids it now: the helper's own start is refused, naming the policy, and nothing starts.
    e.node()
        .supervisor
        .lock()
        .unwrap()
        .set_skip_permissions(agora_node::launch_options::SkipPermissions::Forbid);
    let mut h = e.mcp(&helper);
    let call = h.call("agent_start", json!({"kind": "probe"}));
    let (v, _) = h.result(call);
    assert_eq!(v["error"]["code"], "agent.start_policy", "{v}");
    assert_eq!(v["error"]["params"]["policy"], "forbid", "{v}");
    assert!(e.node().approvals.waiting().is_empty());
}

/// ADR-0170: a grant for the project's leader only refuses every other agent (`reason` `who`), never asking; a node that knows no bound
/// leader for the project knows none (fail-closed).
#[test]
fn a_start_grant_for_the_leader_refuses_any_other_agent() {
    if !supported() {
        return;
    }
    let mut e = Env::new("start-grant-who");
    let folder = e.folder.clone();
    let project = project_of(&e, &folder);
    keep_start_grant(&mut e, &project, &[&folder], 3, "leader", false);
    let parent = e.launch(&folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let (v, _) = m.result(call);
    assert_eq!(v["error"]["code"], "agent.start_not_granted", "{v}");
    assert_eq!(v["error"]["params"]["reason"], "who", "{v}");
    assert!(e.node().approvals.waiting().is_empty());
}

/// ADR-0170 (t-5861 step 2b-2): the owner's grant as the hub carries it: taken once (a replay, or bytes changed after the signature,
/// is refused), listed with the agents it started and its starts this hour, ended (only narrowing: they keep running); "Stop the agents
/// started by agents" finds every agent a grant of the project started, ended or not, and the agents they started, never the asker.
#[test]
fn the_owners_start_grant_is_taken_once_listed_ended_and_finds_what_it_started() {
    if !supported() {
        return;
    }
    let e = Env::new("start-grant-cmds");
    mark_owner(&e);
    let folder = e.folder.clone();
    let project = project_of(&e, &folder);
    let sp = &e.node().spawner;
    let g = signed_grant(&e, &project, &[&folder], 4, "any", false);
    let info = sp.start_grant_set(g.clone(), wall_ms()).unwrap();
    assert_eq!(
        (
            info.running,
            info.starts_this_hour,
            info.grant.as_ref().map(|k| k.grant_id.clone())
        ),
        (0, 0, Some(g.grant_id.clone()))
    );
    let replay = sp.start_grant_set(g.clone(), wall_ms()).unwrap_err();
    assert_eq!(replay.code.as_str(), "approval.signature_invalid");
    let mut changed = signed_grant(&e, &project, &[&folder], 4, "any", false);
    changed.max_running = 9;
    let e2 = sp.start_grant_set(changed, wall_ms()).unwrap_err();
    assert_eq!(e2.code.as_str(), "approval.signature_invalid");

    let parent = e.launch(&folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let helper = v["agent_id"].as_str().unwrap().to_string();
    e.wait_running(&helper);
    let mut h = e.mcp(&helper);
    let call = h.call("agent_start", json!({"kind": "probe"}));
    let (v, is_error) = h.result(call);
    assert!(!is_error, "{v}");
    let grandchild = v["agent_id"].as_str().unwrap().to_string();
    let listed = sp.start_grant_infos(wall_ms());
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].running, listed[0].starts_this_hour), (2, 2));

    // Ended: nothing listed, nothing stopped; what it started is still found for the stop.
    sp.start_grant_end(&project).unwrap();
    sp.start_grant_end(&project).unwrap();
    assert!(sp.start_grant_infos(wall_ms()).is_empty());
    assert!(e.running(&helper) && e.running(&grandchild));
    let mut found: Vec<String> = sp
        .started_for_project(&project)
        .unwrap()
        .iter()
        .map(|a| a.as_str().to_string())
        .collect();
    found.sort();
    let mut want = vec![helper.clone(), grandchild.clone()];
    want.sort();
    assert_eq!(found, want);
    assert!(sp.started_for_project("elsewhere").unwrap().is_empty());
    // As the node's stop does: each one still running, with its helpers.
    for a in &found {
        if e.running(a) {
            e.stop(a, true);
        }
    }
    assert!(!e.running(&helper) && !e.running(&grandchild));
    assert!(e.running(&parent));
}

/// #1119 item 3: a node that is stopping starts no helper, even one a grant covers (it would launch under the lock the stop takes to
/// let its agents go, and nothing counts it): the agent is told `node.offline`, as a command is.
#[test]
fn a_node_that_is_stopping_starts_no_helper_even_under_a_grant() {
    if !supported() {
        return;
    }
    let e = Env::new("stopping");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let p = e.request_of(&parent);
    e.decide(&p, true, 3, false).unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    e.node().begin_stop();
    let call = m.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(m.error_code(call), "node.offline");
    assert_eq!(
        helpers_of(&e, &parent),
        1,
        "a helper started while the node stopped"
    );
    assert_eq!(
        refusals(&e, &parent, "node.offline"),
        1,
        "the refusal is not on record"
    );
}

/// #1150: a decision that comes the moment a start request enters the approval queue (the node may announce what waits at any time,
/// before the spawner has filed it) finds the request: the asker is answered, the decision is recorded after the request, and the
/// asker's slot is free, so it can ask again. Before the fix the decision was refused (`mesh.start_denied`), the request was filed
/// after it, and nothing ever ended it: the asker's `agent_start` calls were refused with `mesh.helper_limit` until it reconnected.
#[test]
fn a_decision_as_the_request_is_made_finds_it_and_frees_the_caller() {
    if !supported() {
        return;
    }
    let e = Env::new("decided-at-once");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    // Denied first, then approved: the second start can be asked only if the first one freed the asker's slot.
    for approved in [false, true] {
        let (reached, go) = e.node().spawner.pause_next_filing();
        let call = m.call("agent_start", json!({"kind": "probe", "prompt": "a"}));
        // A start refused before the queue (its slot, its rate, its asker gone) answers the call at once: said with the failure, as
        // the one Ubuntu CI run that timed out here (on 0fbbe5ab) could not say why.
        let id = match reached.recv_timeout(Duration::from_secs(30)) {
            Ok(id) => id,
            Err(why) => panic!(
                "the start ({}) did not reach the approval queue: {why:?}; the parent runs: {}; the call said: {}",
                if approved { "second" } else { "first" },
                e.running(&parent),
                m.reply()
            ),
        };
        // As listed by the queue (what the node would announce now); it is not filed or announced by the spawner yet.
        let p = e
            .node()
            .approvals
            .waiting()
            .into_iter()
            .find(|p| p.id == id)
            .expect("the request is in the queue");
        let sig = e.sign(&start_signed_message(
            NODE, &p.id, approved, 0, false, &p.detail,
        ));
        let mut client = e.client();
        let resolve = v1::ApprovalResolve {
            approval_id: p.id.clone(),
            approved,
            signer_device_id: DEVICE.into(),
            signature: sig,
            ..Default::default()
        };
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let decider = std::thread::spawn(move || {
            let _ = done_tx.send(client.call(Cmd::ApprovalResolve(resolve)).unwrap());
        });
        // The decision has taken the request out of the queue: it is inside the window.
        wait_until("the decision took the request", || {
            !e.node().approvals.waiting().iter().any(|w| w.id == id)
        });
        // Without the fix the decision finishes here, before the request is filed. With it, the decision waits for the filing, so
        // this wait always runs out.
        let early = done_rx.recv_timeout(Duration::from_millis(500)).ok();
        go.send(()).unwrap();
        let decision = early.unwrap_or_else(|| {
            done_rx
                .recv_timeout(Duration::from_secs(30))
                .expect("no answer to the decision")
        });
        decider.join().unwrap();
        assert!(
            decision.is_ok(),
            "a decision taken as the request was made: {decision:?}"
        );
        if approved {
            let (v, is_error) = m.result(call);
            assert!(!is_error, "{v}");
            let helper = v["agent_id"].as_str().unwrap();
            assert!(e.running(helper));
        } else {
            assert_eq!(m.error_code(call), "mesh.start_denied");
        }
        // The hub never hears of a request after its decision.
        let events = e.node().events.events_after(0);
        let requested = events.iter().position(
            |ev| matches!(&ev.body, Some(Body::ApprovalRequested(a)) if a.approval_id == id),
        );
        let resolved = events.iter().position(
            |ev| matches!(&ev.body, Some(Body::ApprovalResolved(r)) if r.approval_id == id && r.approved == approved && r.signer_device_id == DEVICE),
        );
        assert!(
            matches!((requested, resolved), (Some(a), Some(r)) if a < r),
            "requested at {requested:?}, resolved at {resolved:?}"
        );
    }
    // And again: nothing of the two decisions holds the asker's slot.
    let call = m.call("agent_start", json!({"kind": "probe", "prompt": "b"}));
    let p = e.request_of(&parent);
    e.decide(&p, false, 0, false).unwrap();
    assert_eq!(m.error_code(call), "mesh.start_denied");
}

/// How many helpers `parent` has (running or not).
fn helpers_of(e: &Env, parent: &str) -> usize {
    e.node()
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .filter(|v| v.parent.as_ref().is_some_and(|p| p.as_str() == parent))
        .count()
}

/// t-4229 item 3 (follow-ups: "A report about an agent before its start is still dropped where it is read"): a helper started through
/// the mesh reports its session, modes and state from its adapter at once, and the node's tick records them from its own thread. When
/// the tick does so between the helper's launch and its recorded `AgentStarted`, the hub and the window drop those reports (they need a
/// known agent), so the window never offered the helper's Mode and Model menus. The start says them again after its `AgentStarted`, as
/// the control starts do (`say_session_after_start`). The test holds the launch in that window ([`Spawner::pause_after_launch`]) until
/// the tick has recorded the modes.
#[test]
fn a_helpers_first_reports_are_said_again_after_its_start() {
    if !supported() {
        return;
    }
    let e = Env::new("helper-reports");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let (reached, go) = e.node().spawner.pause_after_launch();
    let call = m.call("agent_start", json!({"kind": "modal"}));
    let p = e.request_of(&parent);
    let sig = e.sign(&start_signed_message(
        NODE, &p.id, true, 0, false, &p.detail,
    ));
    let mut client = e.client();
    let resolve = v1::ApprovalResolve {
        approval_id: p.id.clone(),
        approved: true,
        signer_device_id: DEVICE.into(),
        signature: sig,
        ..Default::default()
    };
    let decider = std::thread::spawn(move || client.call(Cmd::ApprovalResolve(resolve)).unwrap());
    let helper = reached
        .recv_timeout(Duration::from_secs(30))
        .expect("the helper launched");
    let modes = |ev: &v1::Event| matches!(&ev.body, Some(Body::AgentSessionOptions(o)) if o.agent_id == helper && !o.modes.is_empty());
    let session = |ev: &v1::Event| matches!(&ev.body, Some(Body::AgentSessionReported(r)) if r.agent_id == helper);
    wait_until("the tick recorded the helper's modes", || {
        e.node().events.events_after(0).iter().any(modes)
    });
    go.send(()).unwrap();
    assert!(decider.join().unwrap().is_ok(), "the decision");
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    assert_eq!(v["agent_id"], helper.as_str());
    let events = e.node().events.events_after(0);
    let started = events
        .iter()
        .position(|ev| matches!(&ev.body, Some(Body::AgentStarted(s)) if s.agent_id == helper))
        .expect("its start is recorded");
    let modes_before = events[..started].iter().any(modes);
    assert!(modes_before, "the tick took the modes before the start");
    assert!(
        events[started..].iter().any(modes),
        "its modes are said again after its start"
    );
    assert!(
        events[started..].iter().any(session),
        "its session is said after its start"
    );
}

/// How many `agent_start_refused` events with `code` the node recorded for `parent`.
fn refusals(e: &Env, parent: &str, code: &str) -> usize {
    e.node()
        .events
        .events_after(0)
        .iter()
        .filter(|ev| matches!(&ev.body, Some(Body::AgentStartRefused(r)) if r.agent_id == parent && r.code == code))
        .count()
}

/// t-5916: the deciding params of `parent`'s refusals with `code`, oldest first.
fn refusal_details(e: &Env, parent: &str, code: &str) -> Vec<String> {
    e.node()
        .events
        .events_after(0)
        .iter()
        .filter_map(|ev| match &ev.body {
            Some(Body::AgentStartRefused(r)) if r.agent_id == parent && r.code == code => {
                Some(r.detail.clone())
            }
            _ => None,
        })
        .collect()
}

/// #1119 item 3 (review of #1132): a decision that was already being handled when the node began to stop (its command was admitted
/// before) reaches the launch, which reads the stop under the supervisor's lock: nothing starts, and the refusal is on record.
#[test]
fn a_decision_handled_as_the_node_stops_starts_no_helper() {
    if !supported() {
        return;
    }
    let e = Env::new("stopping-decided");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let p = e.request_of(&parent);
    e.node().begin_stop();
    // As the command that verified the decision does next (it was admitted before the stop; a new one is refused).
    e.node()
        .spawner
        .decided(
            &p,
            &v1::ApprovalResolve {
                approval_id: p.id.clone(),
                approved: true,
                signer_device_id: DEVICE.into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(m.error_code(call), "node.offline");
    assert_eq!(
        helpers_of(&e, &parent),
        0,
        "a helper started while the node stopped"
    );
    assert_eq!(
        refusals(&e, &parent, "node.offline"),
        1,
        "the refusal is not on record"
    );
}

#[test]
fn the_folder_ceiling_and_a_decision_that_lets_a_helper_ask() {
    if !supported() {
        return;
    }
    let e = Env::new("folder");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    // A prompt with control characters (hidden keys) is refused before anyone is asked.
    let c = m.call(
        "agent_start",
        json!({"kind": "probe", "prompt": "ok\u{1b}[2Jrm -rf ~\r"}),
    );
    assert_eq!(m.error_code(c), "protocol.invalid_message");
    // A folder that does not exist is refused.
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "folder": e.root.join("nowhere").to_string_lossy()}),
    );
    assert_eq!(m.error_code(call), "mesh.folder_not_allowed");
    // A folder outside the asker's is asked about, marked as outside, and a grant signed with it is not kept.
    let outside = e.root.join("manifests");
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "folder": outside.to_string_lossy()}),
    );
    let p = e.request_of(&parent);
    assert_eq!(
        serde_json::from_str::<Value>(&p.detail).unwrap()["inside"],
        false
    );
    e.decide(&p, true, 5, true).unwrap();
    let (v, _) = m.result(call);
    let out_helper = v["agent_id"].as_str().unwrap().to_string();
    assert!(e.node().approvals.helper_grants().is_empty());
    // ...and a helper started outside may not ask, whatever was signed.
    let mut o = e.mcp(&out_helper);
    let c = o.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(o.error_code(c), "mesh.helper_limit");

    // Inside, a decision that allows it lets the helper ask (one level only).
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let p = e.request_of(&parent);
    e.decide(&p, true, 0, true).unwrap();
    let (v, _) = m.result(call);
    let helper = v["agent_id"].as_str().unwrap().to_string();
    let mut h = e.mcp(&helper);
    // Its own helper must stay inside its folder.
    let c = h.call(
        "agent_start",
        json!({"kind": "probe", "folder": outside.to_string_lossy()}),
    );
    assert_eq!(h.error_code(c), "mesh.folder_not_allowed");
    let c = h.call("agent_start", json!({"kind": "probe"}));
    let p = e.request_of(&helper);
    assert_eq!(
        serde_json::from_str::<Value>(&p.detail).unwrap()["depth"],
        2
    );
    e.decide(&p, true, 0, true).unwrap();
    let (v, _) = h.result(c);
    let grandchild = v["agent_id"].as_str().unwrap().to_string();
    let mut g = e.mcp(&grandchild);
    let c = g.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(g.error_code(c), "mesh.helper_limit");
    // An agent that goes away withdraws what it was waiting for.
    let _waiting = h.call("agent_start", json!({"kind": "screen"}));
    let p = e.request_of(&helper);
    e.stop(&helper, false);
    wait_until("withdrawn", || {
        !e.node().approvals.waiting().iter().any(|w| w.id == p.id)
    });
    assert!(
        e.decide(&p, true, 0, false).is_err(),
        "a decision on a withdrawn request starts nothing"
    );
}

#[test]
fn concurrent_starts_shells_recorded_prompts_and_failed_launches() {
    if !supported() {
        return;
    }
    let e = Env::new("race");
    let parent = e.launch(&e.folder, "probe");
    // Two connections of one agent ask at the same moment: one request reaches the user, the other is refused.
    let (mut a, mut b) = (e.mcp(&parent), e.mcp(&parent));
    let ca = a.call("agent_start", json!({"kind": "probe", "prompt": "one"}));
    let cb = b.call("agent_start", json!({"kind": "probe", "prompt": "two"}));
    let p = e.request_of(&parent);
    std::thread::sleep(Duration::from_millis(300));
    let waiting = e
        .node()
        .approvals
        .waiting()
        .into_iter()
        .filter(|w| w.agent_id == parent)
        .count();
    assert_eq!(waiting, 1);
    e.decide(&p, false, 0, false).unwrap();
    let mut codes = vec![a.error_code(ca), b.error_code(cb)];
    codes.sort();
    assert_eq!(codes, vec!["mesh.helper_limit", "mesh.start_denied"]);

    // A plain terminal program is never covered by a grant, and the request says so.
    let call = a.call("agent_start", json!({"kind": "screen"}));
    let p = e.request_of(&parent);
    assert_eq!(
        serde_json::from_str::<Value>(&p.detail).unwrap()["grant_allowed"],
        false
    );
    e.decide(&p, true, 3, true).unwrap();
    let (v, is_error) = a.result(call);
    assert!(!is_error, "{v}");
    assert!(e.node().approvals.helper_grants().is_empty());
    let resolved = e
        .node()
        .events
        .events_after(0)
        .into_iter()
        .find_map(|ev| match ev.body {
            Some(Body::ApprovalResolved(r)) if r.approval_id == p.id => Some(r),
            _ => None,
        });
    assert_eq!(
        resolved.map(|r| (r.helper_grant, r.helpers_may_start)),
        Some((0, false))
    );

    // Commands for the agent itself are refused; a relative folder is below the asker's own.
    for bad in ["!rm -rf ~", "/clear"] {
        let c = a.call("agent_start", json!({"kind": "probe", "prompt": bad}));
        assert_eq!(a.error_code(c), "protocol.invalid_message", "{bad:?}");
    }
    let call = b.call(
        "agent_start",
        json!({"kind": "probe", "folder": "sub", "prompt": "in sub"}),
    );
    let p = e.request_of(&parent);
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(
        Path::new(detail["folder"].as_str().unwrap()),
        agora_platform::canonicalize_plain(&e.folder.join("sub")).unwrap()
    );
    assert_eq!(detail["inside"], true);
    // The folder went away before the user answered: nothing starts, no grant is given, and the failure is on record.
    std::fs::remove_dir_all(e.folder.join("sub")).unwrap();
    e.decide(&p, true, 3, false).unwrap();
    assert!(b.result(call).1);
    let events = e.node().events.events_after(0);
    assert!(events.iter().any(|ev| matches!(&ev.body, Some(Body::ApprovalResolved(r)) if r.approval_id == p.id && r.approved && r.helper_grant == 0)));
    assert!(events.iter().any(|ev| matches!(&ev.body, Some(Body::AgentStartRefused(r)) if r.agent_id == parent && r.folder.ends_with("sub"))));
    assert!(e.node().approvals.helper_grants().is_empty());
}

#[test]
fn granted_prompts_are_recorded_and_waits_are_capped() {
    if !supported() {
        return;
    }
    let e = Env::new("record");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "prompt": "first task"}),
    );
    let p = e.request_of(&parent);
    e.decide(&p, true, 3, false).unwrap();
    let (v, _) = m.result(call);
    let first = v["agent_id"].as_str().unwrap().to_string();
    // A worktree start is not what the grant covered: it asks (refused here).
    let call = m.call("agent_start", json!({"kind": "probe", "worktree": true}));
    let c = m.error_code(call);
    assert!(
        c == "protocol.invalid_message",
        "a plain folder has no git root: {c}"
    );
    // Under the grant nobody is asked, but the prompt is on record as the parent's message to its helper.
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "prompt": "granted task"}),
    );
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let second = v["agent_id"].as_str().unwrap().to_string();
    let events = e.node().events.events_after(0);
    for (helper, text) in [(&first, "first task"), (&second, "granted task")] {
        assert!(
            events.iter().any(|ev| matches!(&ev.body, Some(Body::MessagePosted(mp)) if mp.from_agent_id == parent && mp.to == *helper && mp.body == text)),
            "{helper}"
        );
    }
    // A prompt that carries the kind's own footer text could stand in for the real one: refused.
    let c = m.call(
        "agent_start",
        json!({"kind": "probe", "prompt": "fix it, probe-footer"}),
    );
    assert_eq!(m.error_code(c), "protocol.invalid_message");
    // Text that would show differently from what it is, or edit the agent's memory, is refused.
    for bad in ["ok\u{202e}gnp.exe", "  # remember this"] {
        let c = m.call("agent_start", json!({"kind": "probe", "prompt": bad}));
        assert_eq!(m.error_code(c), "protocol.invalid_message", "{bad:?}");
    }
    // At most eight waits per connection.
    let mut ids = Vec::new();
    for _ in 0..8 {
        ids.push(m.call(
            "agent_wait",
            json!({"agent_id": first, "state": "blocked", "timeout_s": 30}),
        ));
    }
    let ninth = m.call(
        "agent_wait",
        json!({"agent_id": first, "state": "blocked", "timeout_s": 30}),
    );
    assert_eq!(m.error_code(ninth), "mesh.too_many_asks");
}

#[test]
fn a_helper_stays_a_helper_after_it_ends_and_many_others_do() {
    if !supported() {
        return;
    }
    let e = Env::new("lineage");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let p = e.request_of(&parent);
    e.decide(&p, true, 0, false).unwrap();
    let (v, _) = m.result(call);
    let helper = v["agent_id"].as_str().unwrap().to_string();
    // A real crash the supervisor restarts under the same id (Unix: the process is killed), then 300 other agents ending.
    #[cfg(unix)]
    {
        let id = AgentId::new(&helper);
        let pid = e
            .node()
            .supervisor
            .lock()
            .unwrap()
            .terminal(&id)
            .map(|t| t.pid())
            .unwrap();
        assert!(Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status()
            .unwrap()
            .success());
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let back = e
                .node()
                .supervisor
                .lock()
                .unwrap()
                .list()
                .into_iter()
                .any(|v| v.id == id && v.running && v.restarts >= 1);
            if back {
                break;
            }
            assert!(Instant::now() < end, "the helper was not restarted");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    #[cfg(not(unix))]
    e.node().spawner.agent_ended(&AgentId::new(&helper));
    for i in 0..300 {
        e.node()
            .spawner
            .agent_ended(&AgentId::new(format!("other-{i}")));
    }
    // Still a helper at depth 1 that its decision did not allow to ask: no start, not even in an outside folder.
    let mut h = e.mcp(&helper);
    let c = h.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(h.error_code(c), "mesh.helper_limit");
    let c = h.call(
        "agent_start",
        json!({"kind": "probe", "folder": e.root.join("manifests").to_string_lossy()}),
    );
    assert_eq!(h.error_code(c), "mesh.helper_limit");
    // And the parent still counts it, and still follows it.
    let w = m.call(
        "agent_wait",
        json!({"agent_id": helper, "state": "exited", "timeout_s": 0.2}),
    );
    assert_eq!(m.error_code(w), "mesh.timeout");
}

/// The agent's transcript text, once an agent entry satisfies `done`.
fn agent_says(e: &Env, agent: &str, prompt: &str, done: impl Fn(&str) -> bool) -> String {
    use agora_node::control::{KIND_CHAT_ENTRY, KIND_CHAT_SNAPSHOT};
    use prost::Message as _;
    let mut c = e.client();
    c.call_on(
        3,
        Cmd::ChatSubscribe(v1::ChatSubscribe {
            agent_id: agent.into(),
        }),
    )
    .unwrap()
    .unwrap();
    c.call(Cmd::AgentPrompt(v1::AgentPrompt {
        attachment_ids: Vec::new(),
        agent_id: agent.into(),
        text: prompt.into(),
    }))
    .unwrap()
    .unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        let Some(f) = c.read_frame(Some(Duration::from_millis(200))).unwrap() else {
            continue;
        };
        let entries = match (f.stream_id, f.kind) {
            (3, KIND_CHAT_SNAPSHOT) => {
                v1::ChatSnapshot::decode(f.payload.as_slice())
                    .unwrap()
                    .entries
            }
            (3, KIND_CHAT_ENTRY) => vec![v1::ChatEntry::decode(f.payload.as_slice()).unwrap()],
            _ => continue,
        };
        if let Some(t) = entries
            .into_iter()
            .find(|en| en.role == v1::ChatRole::Agent as i32 && done(&en.text))
        {
            return t.text;
        }
    }
    panic!("{agent} did not answer {prompt}");
}

/// Structured agents (L3 adapters and L2 ACP agents through the bridge) get the mesh too: the node registers them, passes their own
/// endpoint in `session/start` (`mcp_servers`), other agents see them in `agents_list`, and their `agent_start` waits for the user
/// like any agent's.
#[test]
fn an_adapter_agent_is_in_the_mesh_and_its_start_waits_for_the_user() {
    if !supported() {
        return;
    }
    let e = Env::new("adapter-mesh");
    let structured = e.launch(&e.folder, "adapter");
    let own = e.node().mesh.socket_path(&AgentId::new(&structured));
    let said = agent_says(&e, &structured, "mcp-servers", |t| t.starts_with('['));
    let servers: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(servers.as_array().unwrap().len(), 1, "{servers}");
    assert_eq!(servers[0]["name"], "agora-mesh");
    assert_eq!(
        servers[0]["command"],
        std::env::current_exe().unwrap().to_string_lossy().as_ref(),
        "the node's own program, as for a terminal agent"
    );
    assert_eq!(
        servers[0]["args"],
        json!(["mesh", "stdio", "--socket", own.to_string_lossy()])
    );

    // Another agent sees it in the mesh.
    let other = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&other);
    let id = m.call("agents_list", json!({}));
    let (list, is_error) = m.result(id);
    assert!(!is_error, "{list}");
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|a| a["agent_id"] == structured.as_str() && a["kind"] == "adapter"),
        "{list}"
    );

    // Its own endpoint is its identity in the mesh: a start it asks for waits for the user's decision. ADR-0158 step 2: only the
    // adapter's own tree speaks on it, so the test speaks through the fake adapter's relay (`--relay-session`).
    let mut mine = Mcp::connect(&relay(&own));
    let _call = mine.call("agent_start", json!({"kind": "screen", "prompt": "hello"}));
    let p = e.request_of(&structured);
    assert_eq!(p.action, START_ACTION);
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(detail["agent"], structured.as_str());
    assert_eq!(detail["kind"], "screen");

    // A stop takes it out of the mesh and closes its endpoint; a resume joins again and passes the new endpoint.
    e.stop(&structured, false);
    wait_until("endpoint closed", || {
        !e.node().mesh.is_registered(&AgentId::new(&structured))
    });
    e.node()
        .supervisor
        .lock()
        .unwrap()
        .resume(&AgentId::new(&structured), Instant::now())
        .unwrap();
    assert!(e.node().mesh.is_registered(&AgentId::new(&structured)));
    let said = agent_says(&e, &structured, "mcp-servers", |t| t.starts_with('['));
    let servers: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(servers[0]["args"][3], own.to_string_lossy().as_ref());
}

/// The command lines the probe agents reported, by the folder each ran in. Only placed reports (`probe-<pid>.json`): one still being
/// placed (`.json.tmp`) is renamed away between two reads.
fn probe_args(root: &Path) -> Vec<Vec<String>> {
    std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("probe-") && name.ends_with(".json")
        })
        .filter_map(|e| serde_json::from_slice::<Value>(&std::fs::read(e.path()).ok()?).ok())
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

/// #1150 (a Windows flake): the fake agent writes its report as `probe-<pid>.json.tmp` and then renames it, so a report still being
/// placed is a whole file under another name. Read as one, it was counted, then gone on the next read: a wait for two reports passed
/// and the reports read after it were one ("only the helper runs with the flag": 0).
#[test]
fn a_probe_report_still_being_placed_is_not_read() {
    let root = std::env::temp_dir().join(format!("spawn-{}-placing", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let report = |args: &[&str]| json!({"cwd": "/", "args": args}).to_string();
    std::fs::write(root.join("probe-1.json"), report(&["probe"])).unwrap();
    std::fs::write(
        root.join("probe-2.json.tmp"),
        report(&["probe", "--fake-skip-permissions"]),
    )
    .unwrap();
    assert_eq!(probe_args(&root), [vec!["probe".to_string()]]);
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0059: an agent started with an option that skips permissions starts helpers without it. The helper is started from its plain
/// manifest command (no option, no badge) even though the parent has one, its `AgentStarted` names none, and a grant (the decision's
/// "up to N like this") does not change that.
#[test]
fn a_helper_never_inherits_a_launch_option() {
    if !supported() {
        return;
    }
    let e = Env::new("options");
    let parent = e.launch_with(&e.folder, "probe", &["skip-permissions!"]);
    wait_until("parent report", || probe_args(&e.root).len() == 1);
    assert!(probe_args(&e.root)[0].contains(&"--fake-skip-permissions".to_string()));
    let view = |id: &str| {
        e.node()
            .supervisor
            .lock()
            .unwrap()
            .list()
            .into_iter()
            .find(|v| v.id.as_str() == id)
            .unwrap()
    };
    assert!(view(&parent).skips_permissions);
    assert_eq!(view(&parent).launch_options, ["skip-permissions"]);

    let mut m = e.mcp(&parent);
    // An extra argument naming the option is no way in either.
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "launch_options": ["skip-permissions"]}),
    );
    let p = e.request_of(&parent);
    e.decide(&p, true, 2, false).unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let helper = v["agent_id"].as_str().unwrap().to_string();
    wait_until("helper report", || probe_args(&e.root).len() == 2);
    let with_flag = probe_args(&e.root)
        .iter()
        .filter(|a| a.contains(&"--fake-skip-permissions".to_string()))
        .count();
    assert_eq!(with_flag, 1, "only the parent runs with the flag");
    assert!(!view(&helper).skips_permissions);
    assert!(view(&helper).launch_options.is_empty());
    let events = e.node().events.events_after(0);
    assert!(events.iter().any(|ev| matches!(&ev.body, Some(Body::AgentStarted(s)) if s.agent_id == parent && s.skips_permissions && s.launch_options == ["skip-permissions"])));
    assert!(events.iter().any(|ev| matches!(&ev.body, Some(Body::AgentStarted(s)) if s.agent_id == helper && !s.skips_permissions && s.launch_options.is_empty())));
}

/// ADR-0066: an agent's `agent_start` may carry settings. They are checked against the node's manifest before anyone is asked, shown on
/// the card (in the manifest's order, with the manifest's label), signed under `agora-approval-start-v2`, and applied exactly as shown;
/// a signature over anything else (the v1 message, other settings) starts nothing.
#[test]
fn a_helper_starts_with_the_settings_the_user_was_shown_and_signed() {
    if !supported() {
        return;
    }
    let e = Env::new("settings");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    // Refused before the user is asked: an undeclared setting, a value that would be a flag, a setting that is not a string.
    for (settings, code) in [
        (json!({"mode": "plan"}), "agent.setting_unknown"),
        // (six `agent_start` calls a minute are allowed, refused ones count; the value rules are tested in `launch_options`)
        (
            json!({"model": "--fake-skip-permissions"}),
            "agent.setting_invalid",
        ),
    ] {
        let id = m.call(
            "agent_start",
            json!({"kind": "probe", "settings": settings}),
        );
        assert_eq!(m.error_code(id), code, "{settings}");
    }
    let id = m.call(
        "agent_start",
        json!({"kind": "probe", "settings": {"model": 5}}),
    );
    assert_eq!(m.error_code(id), "mesh.bad_argument");
    assert!(
        e.node().approvals.waiting().is_empty(),
        "nothing was asked about"
    );

    // Asked in the manifest's order whatever order the call used; the card carries the labels; no grant is offered.
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "settings": {"model": "gpt-6.1-sol", "effort": "high"}}),
    );
    let p = e.request_of(&parent);
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(
        detail["settings"],
        json!([
            {"id": "model", "label": "setting-model", "value": "gpt-6.1-sol"},
            {"id": "effort", "label": "setting-effort", "value": "high"},
        ])
    );
    assert_eq!(detail["grant_allowed"], false);
    let signed = agora_node::approvals::detail_settings(&p.detail);
    let v2 = |settings: &[(String, String)], detail: &str| {
        e.sign(&agora_node::approvals::start_signed_message_v2(
            NODE, &p.id, true, 0, false, settings, detail,
        ))
    };
    // The v1 message (a client that does not know settings), other settings, the same ones reordered or extended: all refused.
    let mut reordered = signed.clone();
    reordered.reverse();
    let mut changed = signed.clone();
    changed[0].1 = "gpt-6.1-terra".into();
    let mut extra = signed.clone();
    extra.push(("mode".into(), "plan".into()));
    let attempts = [
        e.sign(&start_signed_message(
            NODE, &p.id, true, 0, false, &p.detail,
        )),
        v2(&[], &p.detail),
        v2(&reordered, &p.detail),
        v2(&changed, &p.detail),
        v2(&extra, &p.detail),
        v2(&signed[..1], &p.detail),
        v2(&signed, &p.detail.replace("gpt-6.1-sol", "gpt-6.1-terra")),
    ];
    for sig in attempts {
        assert_eq!(
            e.resolve(&p, true, 0, false, sig).unwrap_err().code,
            "approval.signature_invalid"
        );
    }
    // The parent writes its report on its own time; wait for it so a slow start is not counted as "nothing runs".
    wait_until("parent report", || !probe_args(&e.root).is_empty());
    assert_eq!(probe_args(&e.root).len(), 1, "only the parent runs");
    // The decision over exactly what was shown starts the helper with exactly those arguments.
    e.resolve(&p, true, 0, false, v2(&signed, &p.detail))
        .unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    wait_until("helper report", || probe_args(&e.root).len() == 2);
    let args = probe_args(&e.root);
    let helper_args = args
        .iter()
        .find(|a| a.contains(&"--fake-model".to_string()))
        .expect("the helper got the model");
    let at = helper_args
        .iter()
        .position(|a| a == "--fake-model")
        .unwrap();
    assert_eq!(
        helper_args[at..at + 4],
        ["--fake-model", "gpt-6.1-sol", "--fake-effort", "high"]
    );
    assert!(!helper_args.contains(&"--fake-skip-permissions".to_string()));
    assert_eq!(
        args.iter()
            .filter(|a| a.contains(&"--fake-model".to_string()))
            .count(),
        1,
        "the parent runs without it"
    );

    // A grant never covers a start with settings, and a start without them under a grant is unchanged.
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let p2 = e.request_of(&parent);
    assert!(serde_json::from_str::<Value>(&p2.detail)
        .unwrap()
        .get("settings")
        .is_none());
    e.decide(&p2, true, 3, false).unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "settings": {"effort": "low"}}),
    );
    let p3 = e.request_of(&parent);
    assert_ne!(
        p3.id, p2.id,
        "asked again: the grant does not cover settings"
    );
    e.stop(&parent, true);
    let _ = call;
}

/// ADR-0066: the node, not the card, refuses a grant (and leave to ask in turn) on a request with settings: a decision that was signed
/// with `helper_grant` and `helpers_may_start` over such a request starts the helper and grants nothing, while one without settings
/// still grants.
#[test]
fn a_request_with_settings_is_never_granted_even_when_the_decision_says_so() {
    if !supported() {
        return;
    }
    let e = Env::new("settings-grant");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "settings": {"effort": "low"}}),
    );
    let p = e.request_of(&parent);
    let signed = agora_node::approvals::detail_settings(&p.detail);
    let sig = e.sign(&agora_node::approvals::start_signed_message_v2(
        NODE, &p.id, true, 3, true, &signed, &p.detail,
    ));
    e.resolve(&p, true, 3, true, sig).unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let helper = v["agent_id"].as_str().unwrap().to_string();
    // No grant: the next start (without settings) is asked about, and the helper may not ask in turn.
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let p2 = e.request_of(&parent);
    assert_ne!(p2.id, p.id);
    let mut h = e.mcp(&helper);
    let id = h.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(h.error_code(id), "mesh.helper_limit");
    // A request without settings still grants, as before.
    e.decide(&p2, true, 3, false).unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let call = m.call("agent_start", json!({"kind": "probe"}));
    let (v, is_error) = m.result(call);
    assert!(!is_error, "started under the grant without asking: {v}");
    e.stop(&parent, true);
}

/// ADR-0059 decision 5: an agent's `agent_start` may name launch options, so a helper acts without asking, but only when the user's
/// signed decision names them. They are checked against the node's manifest and the owner's policy before anyone is asked, shown on the
/// card with whether each skips permissions, signed under `agora-approval-start-v3`, never covered by a grant, and the helper carries
/// the "does not ask" badge.
#[test]
fn a_helper_acts_without_asking_only_when_the_signed_decision_names_it() {
    if !supported() {
        return;
    }
    let e = Env::new("helper-options");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    // Refused before the user is asked: an option the kind does not declare, one that is not a string, one the owner forbids.
    let id = m.call(
        "agent_start",
        json!({"kind": "probe", "options": ["no-such-option"]}),
    );
    assert_eq!(m.error_code(id), "agent.option_invalid");
    let id = m.call("agent_start", json!({"kind": "probe", "options": [5]}));
    assert_eq!(m.error_code(id), "mesh.bad_argument");
    e.node()
        .supervisor
        .lock()
        .unwrap()
        .set_skip_permissions(agora_node::launch_options::SkipPermissions::Forbid);
    let id = m.call(
        "agent_start",
        json!({"kind": "probe", "options": ["skip-permissions"]}),
    );
    assert_eq!(m.error_code(id), "agent.option_forbidden");
    assert!(
        e.node().approvals.waiting().is_empty(),
        "nothing was asked about"
    );
    e.node()
        .supervisor
        .lock()
        .unwrap()
        .set_skip_permissions(agora_node::launch_options::SkipPermissions::Allow);

    // The card names the option and that it skips permissions; no grant is offered.
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "options": ["skip-permissions"], "settings": {"effort": "high"}}),
    );
    let p = e.request_of(&parent);
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(
        detail["launch_options"],
        json!([{"id": "skip-permissions", "label": "option-skip-permissions", "skips_permissions": true}])
    );
    assert_eq!(detail["grant_allowed"], false);
    let settings = agora_node::approvals::detail_settings(&p.detail);
    let options = agora_node::approvals::detail_launch_options(&p.detail);
    assert_eq!(options, ["skip-permissions"]);
    let v3 = |settings: &[(String, String)], options: &[String], detail: &str| {
        e.sign(&agora_node::approvals::start_signed_message_v3(
            NODE, &p.id, true, 0, false, settings, options, detail,
        ))
    };
    // What a client that does not know options signs (v1, v2), and v3 over anything but what was shown: all refused.
    let attempts = [
        e.sign(&start_signed_message(
            NODE, &p.id, true, 0, false, &p.detail,
        )),
        e.sign(&agora_node::approvals::start_signed_message_v2(
            NODE, &p.id, true, 0, false, &settings, &p.detail,
        )),
        v3(&settings, &[], &p.detail),
        v3(&[], &options, &p.detail),
        v3(
            &settings,
            &["skip-permissions".into(), "x".into()],
            &p.detail,
        ),
        v3(
            &settings,
            &options,
            &p.detail
                .replace("\"skips_permissions\":true", "\"skips_permissions\":false"),
        ),
    ];
    for sig in attempts {
        assert_eq!(
            e.resolve(&p, true, 0, false, sig).unwrap_err().code,
            "approval.signature_invalid"
        );
    }
    // The parent writes its report on its own time; wait for it so a slow start is not counted as "nothing runs".
    wait_until("parent report", || !probe_args(&e.root).is_empty());
    assert_eq!(probe_args(&e.root).len(), 1, "only the parent runs");
    // The decision over exactly what was shown starts the helper with the option; a grant signed with it is ignored.
    let sig = e.sign(&agora_node::approvals::start_signed_message_v3(
        NODE, &p.id, true, 3, true, &settings, &options, &p.detail,
    ));
    // A decision that finds no request (`protocol.invalid_message`, `approval_id`; CI and blackview flakes) says what took it: the
    // request's own resolution, the parent's exit or restart, or nothing the node said (a dropped connection).
    if let Err(err) = e.resolve(&p, true, 3, true, sig) {
        let said: Vec<String> = e
            .node()
            .events
            .events_after(0)
            .into_iter()
            .filter_map(|ev| match ev.body {
                Some(Body::ApprovalResolved(r)) if r.approval_id == p.id => {
                    Some(format!("ApprovalResolved {r:?}"))
                }
                Some(Body::AgentExited(x)) if x.agent_id == parent => {
                    Some(format!("AgentExited {x:?}"))
                }
                Some(Body::AgentStarted(s)) if s.agent_id == parent => {
                    Some(format!("AgentStarted (parent, again?) run {:?}", s.run_id))
                }
                Some(Body::AgentStateChanged(s)) if s.agent_id == parent => {
                    Some(format!("AgentStateChanged {:?}", s.state))
                }
                _ => None,
            })
            .collect();
        panic!(
            "the signed decision found no request: {err:?}; still waiting: {:?}; the node said: {said:#?}; parent reports: {}",
            e.node().approvals.waiting().iter().map(|w| &w.id).collect::<Vec<_>>(),
            probe_args(&e.root).len()
        );
    }
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
    let helper = v["agent_id"].as_str().unwrap().to_string();
    wait_until("helper report", || probe_args(&e.root).len() == 2);
    let with_flag: Vec<_> = probe_args(&e.root)
        .into_iter()
        .filter(|a| a.contains(&"--fake-skip-permissions".to_string()))
        .collect();
    assert_eq!(with_flag.len(), 1, "only the helper runs with the flag");
    assert!(with_flag[0].contains(&"--fake-effort".to_string()));
    let view = e
        .node()
        .supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id.as_str() == helper)
        .unwrap();
    assert!(view.skips_permissions);
    assert_eq!(view.launch_options, ["skip-permissions"]);
    let events = e.node().events.events_after(0);
    assert!(events.iter().any(|ev| matches!(&ev.body, Some(Body::AgentStarted(s)) if s.agent_id == helper && s.skips_permissions && s.launch_options == ["skip-permissions"] && s.parent_agent_id == parent)));
    // No grant came with it: the next start, with or without the option, is asked about, and the helper may not ask in turn.
    let mut h = e.mcp(&helper);
    let id = h.call("agent_start", json!({"kind": "probe"}));
    assert_eq!(h.error_code(id), "mesh.helper_limit");
    let call = m.call(
        "agent_start",
        json!({"kind": "probe", "options": ["skip-permissions"]}),
    );
    let p2 = e.request_of(&parent);
    assert_ne!(p2.id, p.id, "asked again: no grant covers an option");
    e.stop(&parent, true);
    let _ = call;
}

/// #1147 (audit of #1157): a value the node holds, in the caller's prompt or its folder's name, never reaches the helper-start card
/// (the queue, the hub's event, the window): the detail the start signature binds holds it replaced, so a decision over what the card
/// showed still starts the helper.
#[test]
fn a_secret_in_a_helper_starts_prompt_never_reaches_its_card() {
    if !supported() {
        return;
    }
    // Letters only: the card's folder path holds the test's process id, whose digits could match a piece of a value with a digit run.
    let value = "SK-HELPER-qwertyuiop-ABCDEFGHIJ";
    let e = Env::with_secret("secret", Some(value));
    let folder = e.folder.join(format!("dir-{value}"));
    std::fs::create_dir_all(&folder).unwrap();
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let call = m.call(
        "agent_start",
        json!({"kind": "screen", "prompt": format!("use {value} to log in"), "folder": folder}),
    );
    let p = e.request_of(&parent);
    let pieces: Vec<&str> = (0..=value.len() - 4).map(|i| &value[i..i + 4]).collect();
    let leaks = |t: &str| pieces.iter().filter(|x| t.contains(**x)).count();
    assert_eq!(leaks(&p.detail), 0, "{}", p.detail);
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(detail["prompt"], "use <redacted> to log in");
    let events = e.node().events.events_after(0);
    let shown: Vec<String> = events
        .iter()
        .filter_map(|ev| match &ev.body {
            Some(Body::ApprovalRequested(a)) => Some(a.detail.clone()),
            _ => None,
        })
        .collect();
    assert!(!shown.is_empty());
    assert!(shown.iter().all(|d| leaks(d) == 0), "{shown:?}");
    // The decision signs what the card showed; the helper starts.
    e.decide(&p, true, 0, false).unwrap();
    let (v, is_error) = m.result(call);
    assert!(!is_error, "{v}");
}

fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// ADR-0119: a start another machine asks for, as the hub carries it (origin and root written by the hub).
/// G010 (t-580): what the asking machine's agent reads of a helper here (`agent_output` through the hub, `HelperFollowResult`) holds
/// the node's secret values replaced: the helper's screen shows one, the lines that leave this machine do not.
#[test]
fn a_helper_followed_from_another_machine_shows_no_secret() {
    use agora_node::approvals::{start_signed_message_v4, REMOTE_START_ACTION};
    if !supported() {
        return;
    }
    let value = "SK-FOLLOW-qwertyuiop-ABCDEFGHIJ";
    let e = Env::with_secret("remote-follow", Some(value));
    std::fs::write(
        e.root.join("screen.toml"),
        format!("[[frame]]\ntext = \"key {value} ok\\n> \"\ndelay_ms = 120000\n"),
    )
    .unwrap();
    let sp = &e.node().spawner;
    let mut ask = remote_ask(&e, 1, 9);
    ask.kind = "screen".into();
    let first = sp.remote_start(&ask, wall_ms()).unwrap();
    let p = e
        .node()
        .approvals
        .waiting()
        .into_iter()
        .find(|p| p.id == first.approval_id)
        .unwrap();
    assert_eq!(p.action, REMOTE_START_ACTION);
    let grant = v1::RemoteGrant::default();
    let sig = e.sign(&start_signed_message_v4(
        NODE,
        p.remote.as_ref().unwrap(),
        &p.id,
        true,
        &[],
        &[],
        &grant,
        &p.detail,
    ));
    e.client()
        .call(Cmd::ApprovalResolve(v1::ApprovalResolve {
            approval_id: p.id.clone(),
            approved: true,
            signer_device_id: DEVICE.into(),
            signature: sig,
            remote_grant: Some(grant),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let results = sp.take_remote_results();
    let helper = results[0].agent_id.clone();
    assert!(
        !helper.is_empty() && results[0].error.is_none(),
        "{results:?}"
    );
    let follow = v1::HelperFollow {
        agent_id: helper.clone(),
        from_agent: "agent-3".into(),
        from_run_id: vec![9; 16],
        origin: "mac".into(),
        wait_state: String::new(),
        wait_ms: 0,
        lines: 5,
    };
    // The helper's screen shows the line (read as the node reads it), then its follow answer is taken.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut seen = sp.remote_follow(&follow).unwrap();
    while !seen.lines.iter().any(|l| l.contains("ok")) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(100));
        seen = sp.remote_follow(&follow).unwrap();
    }
    assert_eq!(seen.source, "screen", "{seen:?}");
    let text = seen.lines.join("\n");
    assert!(text.contains("key ") && text.contains(" ok"), "{text}");
    let pieces: Vec<&str> = (0..=value.len() - 4).map(|i| &value[i..i + 4]).collect();
    assert!(!pieces.iter().any(|x| text.contains(x)), "{text}");
    e.stop(&helper, true);
}

fn remote_ask(e: &Env, start: u8, run: u8) -> v1::HelperStart {
    v1::HelperStart {
        start_id: vec![start; 16],
        target_node: NODE.into(),
        kind: "probe".into(),
        folder: agora_platform::canonicalize_plain(&e.folder)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        prompt: String::new(),
        from_agent: "agent-3".into(),
        from_run_id: vec![run; 16],
        origin: "mac".into(),
        from_agent_kind: "claude-code".into(),
        depth: 0,
        root_node: "mac".into(),
        root_agent: "agent-3".into(),
        root_run_id: vec![run; 16],
        ..Default::default()
    }
}

/// ADR-0170 (t-5861 2b-3): a start carried from another machine for a project this machine's owner granted is decided by the grant
/// alone: covered, it starts with no card and is answered `granted` with the start grant's id; not covered, the grant's code is the
/// answer and the refusal is on record; a start that names no project here still raises ADR-0119's card.
#[test]
fn a_start_from_another_machine_under_the_start_grant_needs_no_card() {
    if !supported() {
        return;
    }
    let mut e = Env::new("remote-start-grant");
    let folder = e.folder.clone();
    let project = project_of(&e, &folder);
    let grant = keep_start_grant(&mut e, &project, &[&folder], 3, "any", false);
    let sp = &e.node().spawner;
    sp.set_remote_helpers(true);
    let granted_ask = |start: u8, kind: &str| {
        let mut ask = remote_ask(&e, start, 9);
        ask.kind = kind.into();
        ask.from_project_id = project.clone();
        ask
    };
    let first = sp
        .remote_start(&granted_ask(1, "probe"), wall_ms())
        .unwrap();
    assert!(
        first.granted && first.grant_id == grant && first.approval_id.is_empty(),
        "{first:?}"
    );
    let results = sp.take_remote_results();
    assert_eq!(results.len(), 1, "{results:?}");
    assert!(results[0].error.is_none(), "{results:?}");
    let helper = results[0].agent_id.clone();
    let s = started_events(&e)
        .into_iter()
        .find(|s| s.agent_id == helper)
        .expect("announced");
    // Named as a carried start (its asker on the other machine), under the start grant, not a standing grant; no run here asked.
    assert_eq!(
        (
            s.parent_node_id.as_str(),
            s.parent_node_agent_id.as_str(),
            s.grant_id.as_str(),
            s.start_grant_id.as_str()
        ),
        ("mac", "agent-3", "", grant.as_str())
    );
    assert!(s.parent_run_id.is_empty());
    assert!(e.node().approvals.waiting().is_empty());

    // A kind the grant does not list: the grant's code is the answer, on record with its param, and nobody is asked.
    let refused = sp
        .remote_start(&granted_ask(2, "screen"), wall_ms())
        .unwrap_err();
    assert_eq!(refused.code.as_str(), "agent.start_not_granted");
    assert_eq!(
        refusal_details(&e, "mac/agent-3", "agent.start_not_granted"),
        ["kind"]
    );
    assert!(e.node().approvals.waiting().is_empty());

    // A start that names no project (an older machine) is ADR-0119's as before: a card.
    let card = sp.remote_start(&remote_ask(&e, 3, 9), wall_ms()).unwrap();
    assert!(!card.granted && !card.approval_id.is_empty(), "{card:?}");
}

/// ADR-0170 (t-5861 2b-3): a grant for the project's leader covers a carried start only from the leader's bound run on its machine; any
/// other asker there is refused (`reason` `who`), never asked, and a machine that knows no bound leader for the project knows none.
#[test]
fn a_start_from_another_machine_under_a_leaders_grant_refuses_any_other_agent() {
    if !supported() {
        return;
    }
    let mut e = Env::new("remote-start-who");
    let folder = e.folder.clone();
    let project = project_of(&e, &folder);
    keep_start_grant(&mut e, &project, &[&folder], 3, "leader", false);
    let sp = &e.node().spawner;
    sp.set_remote_helpers(true);
    let mut ask = remote_ask(&e, 1, 9);
    ask.from_project_id = project.clone();
    let refused = sp.remote_start(&ask, wall_ms()).unwrap_err();
    assert_eq!(refused.code.as_str(), "agent.start_not_granted");
    assert_eq!(
        refused.params.get("reason"),
        Some(&agora_protocol::ParamValue::Str("who".into()))
    );
    assert!(e.node().approvals.waiting().is_empty());
}

fn started_events(e: &Env) -> Vec<v1::AgentStarted> {
    e.node()
        .events
        .events_after(0)
        .into_iter()
        .filter_map(|ev| match ev.body {
            Some(Body::AgentStarted(s)) => Some(s),
            _ => None,
        })
        .collect()
}

/// ADR-0119 step 2: off unless the node's policy allows it; the first start from another machine raises an `agent.start.remote`
/// card decided over v4; a standing grant then covers the next starts of that run, up to its number, without a card; the helper
/// names its parent on the other machine; the outcome is queued for the hub; a revoked grant covers nothing.
#[test]
fn a_start_from_another_machine_asks_once_and_a_grant_covers_the_next() {
    use agora_node::approvals::{start_signed_message_v4, REMOTE_START_ACTION};
    if !supported() {
        return;
    }
    let e = Env::new("remote");
    let sp = &e.node().spawner;
    // The owner's policy decides (`mesh.remote_helpers`, on by default with `mesh.remote`).
    sp.set_remote_helpers(false);
    let refused = sp
        .remote_start(&remote_ask(&e, 1, 9), wall_ms())
        .unwrap_err();
    assert_eq!(refused.code.as_str(), "node.policy_denied");
    sp.set_remote_helpers(true);
    // A folder that is not a full path on this machine is refused before anyone is asked.
    let mut relative = remote_ask(&e, 1, 9);
    relative.folder = "work".into();
    assert_eq!(
        sp.remote_start(&relative, wall_ms())
            .unwrap_err()
            .code
            .as_str(),
        "mesh.folder_not_allowed"
    );
    let first = sp.remote_start(&remote_ask(&e, 1, 9), wall_ms()).unwrap();
    assert!(
        !first.granted && !first.approval_id.is_empty() && first.ttl_ms > 0,
        "{first:?}"
    );
    let p = e
        .node()
        .approvals
        .waiting()
        .into_iter()
        .find(|p| p.id == first.approval_id)
        .unwrap();
    assert_eq!(p.action, REMOTE_START_ACTION);
    let detail: Value = serde_json::from_str(&p.detail).unwrap();
    assert_eq!(
        (
            detail["origin_node"].as_str(),
            detail["origin_agent_kind"].as_str()
        ),
        (Some("mac"), Some("claude-code"))
    );
    let grant = v1::RemoteGrant {
        max_running: 2,
        ..Default::default()
    };
    let sig = e.sign(&start_signed_message_v4(
        NODE,
        p.remote.as_ref().unwrap(),
        &p.id,
        true,
        &[],
        &[],
        &grant,
        &p.detail,
    ));
    e.client()
        .call(Cmd::ApprovalResolve(v1::ApprovalResolve {
            approval_id: p.id.clone(),
            approved: true,
            signer_device_id: DEVICE.into(),
            signature: sig,
            remote_grant: Some(grant),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let results = sp.take_remote_results();
    assert_eq!(results.len(), 1, "{results:?}");
    let helper = results[0].agent_id.clone();
    assert!(
        !helper.is_empty() && results[0].error.is_none(),
        "{results:?}"
    );
    assert_eq!(
        (results[0].to_node.as_str(), results[0].start_id.clone()),
        ("mac", vec![1; 16])
    );
    let s = started_events(&e)
        .into_iter()
        .find(|s| s.agent_id == helper)
        .unwrap();
    assert_eq!(
        (
            s.parent_agent_id.as_str(),
            s.parent_node_id.as_str(),
            s.parent_node_agent_id.as_str(),
            s.grant_id.as_str()
        ),
        ("", "mac", "agent-3", "")
    );
    // The next start of the same run is covered: no card, the grant named on its `AgentStarted`.
    let second = sp.remote_start(&remote_ask(&e, 2, 9), wall_ms()).unwrap();
    assert!(second.granted && second.grant_id == p.id, "{second:?}");
    let r2 = sp.take_remote_results();
    let s2 = started_events(&e)
        .into_iter()
        .find(|s| s.agent_id == r2[0].agent_id)
        .unwrap();
    assert_eq!(s2.grant_id, p.id);
    let listed = sp.remote_grants(wall_ms());
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].origin_node.as_str(), listed[0].max_running),
        ("mac", 2)
    );
    // Another run of the same agent is not covered (a grant without `chain` is for the asking run only): it is asked.
    let other_run = sp.remote_start(&remote_ask(&e, 3, 8), wall_ms()).unwrap();
    assert!(!other_run.granted);
    // Revoked: the same run is asked again (its card limit per machine is 2: this is the second).
    assert!(sp.revoke_remote_grant(&p.id));
    assert!(sp.remote_grants(wall_ms()).is_empty());
    let after = sp.remote_start(&remote_ask(&e, 4, 9), wall_ms()).unwrap();
    assert!(!after.granted);
    // A third card from the same machine while two wait is refused.
    let over = sp
        .remote_start(&remote_ask(&e, 5, 9), wall_ms())
        .unwrap_err();
    assert_eq!(over.code.as_str(), "mesh.helper_limit");
    assert!(e.running(&helper));
    // Following: only the asking run on the asking machine may.
    let follow = |origin: &str, run: u8| v1::HelperFollow {
        agent_id: helper.clone(),
        from_agent: "agent-3".into(),
        from_run_id: vec![run; 16],
        origin: origin.into(),
        wait_state: String::new(),
        wait_ms: 0,
        lines: 5,
    };
    let seen = sp.remote_follow(&follow("mac", 9)).unwrap();
    assert!(
        ["working", "idle", "blocked", "unknown"].contains(&seen.state.as_str()),
        "{seen:?}"
    );
    for (origin, run) in [("win", 9), ("mac", 8)] {
        assert_eq!(
            sp.remote_follow(&follow(origin, run))
                .unwrap_err()
                .code
                .as_str(),
            "agent.not_found"
        );
    }
    // The asker's call ended: that card is withdrawn; the other run's card stays.
    let waiting = |id: &str| e.node().approvals.waiting().iter().any(|p| p.id == id);
    assert!(waiting(&after.approval_id) && waiting(&other_run.approval_id));
    let release = |start: Vec<u8>, run: u8, stop: bool| v1::HelperRelease {
        from_agent: "agent-3".into(),
        from_run_id: vec![run; 16],
        start_id: start,
        stop_helpers: stop,
        origin: "mac".into(),
    };
    assert!(sp
        .remote_release(&release(vec![4; 16], 9, false))
        .unwrap()
        .is_empty());
    assert!(!waiting(&after.approval_id) && waiting(&other_run.approval_id));
    // A person stopped the asker with its helpers: both of that run's helpers here are named for stopping, and its follow rights end.
    let mut stop = sp.remote_release(&release(Vec::new(), 9, true)).unwrap();
    stop.sort();
    let mut expected = vec![helper.clone(), r2[0].agent_id.clone()];
    expected.sort();
    assert_eq!(stop, expected);
    assert_eq!(
        sp.remote_follow(&follow("mac", 9))
            .unwrap_err()
            .code
            .as_str(),
        "agent.not_found"
    );
}

/// Review of ADR-0119 step 2, finding 1: a standing grant ends once its signer is no longer trusted (the trusted-devices file is read
/// again when it changed): the next start is asked again.
#[test]
fn a_standing_grant_ends_when_its_signer_is_no_longer_trusted() {
    use agora_node::approvals::start_signed_message_v4;
    if !supported() {
        return;
    }
    let e = Env::new("remote-trust");
    let sp = &e.node().spawner;
    sp.set_remote_helpers(true);
    let first = sp.remote_start(&remote_ask(&e, 1, 9), wall_ms()).unwrap();
    let p = e
        .node()
        .approvals
        .waiting()
        .into_iter()
        .find(|p| p.id == first.approval_id)
        .unwrap();
    let grant = v1::RemoteGrant {
        max_running: 3,
        ..Default::default()
    };
    let sig = e.sign(&start_signed_message_v4(
        NODE,
        p.remote.as_ref().unwrap(),
        &p.id,
        true,
        &[],
        &[],
        &grant,
        &p.detail,
    ));
    e.client()
        .call(Cmd::ApprovalResolve(v1::ApprovalResolve {
            approval_id: p.id.clone(),
            approved: true,
            signer_device_id: DEVICE.into(),
            signature: sig,
            remote_grant: Some(grant),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    // t-13471: the file is there and cannot be read (a folder stands in its place): the grant decides nothing, and it has not ended.
    let file = e.root.join("data/trusted-devices");
    let away = e.root.join("data/trusted-devices-away");
    std::fs::rename(&file, &away).unwrap();
    std::fs::create_dir(&file).unwrap();
    let ask = remote_ask(&e, 4, 9);
    let unknown = sp.remote_start(&ask, wall_ms()).unwrap();
    assert!(!unknown.granted, "{unknown:?}");
    assert_eq!(sp.remote_grants(wall_ms()).len(), 1);
    // Its card is withdrawn: it would count as one of the asker's three helpers.
    sp.remote_release(&v1::HelperRelease {
        from_agent: ask.from_agent.clone(),
        from_run_id: ask.from_run_id.clone(),
        start_id: ask.start_id.clone(),
        stop_helpers: false,
        origin: ask.origin.clone(),
    })
    .unwrap();
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&away, &file).unwrap();
    // Read again, the grant decides as before.
    assert!(
        sp.remote_start(&remote_ask(&e, 2, 9), wall_ms())
            .unwrap()
            .granted
    );
    // The owner removes the device (a newer file: its time must move for the node to read it again).
    std::thread::sleep(Duration::from_millis(1100));
    std::fs::write(e.root.join("data/trusted-devices"), "").unwrap();
    let next = sp.remote_start(&remote_ask(&e, 3, 9), wall_ms()).unwrap();
    assert!(!next.granted, "{next:?}");
    assert!(sp.remote_grants(wall_ms()).is_empty());
}

/// F2406 (agent-182's K11 audit, ADR-0119 Amendment A): a helper another machine started here, at depth 3, may not ask to start helpers;
/// resumed after this node restarts, it is still held at the limit, since its resume restores no decision. It has no local parent (a
/// remote start sets none), so its lineage comes from the start's own record: the asking machine and agent. An older ledger that kept the
/// machine but not the agent fails closed the same way, never as a person's own agent (`blank_agent`).
fn a_remote_helper_resumed_after_a_restart(name: &str, blank_agent: bool) {
    use agora_node::approvals::start_signed_message_v4;
    if !supported() {
        return;
    }
    let mut e = Env::new(name);
    let ready = |node: &Node| {
        node.spawner.set_remote_helpers(true);
        // A link exists (no hub behind it): the node's own checks run before anything would be sent.
        node.spawner
            .set_link(agora_node::uplink_client::MeshOut::new());
    };
    ready(e.node());
    let mut ask = remote_ask(&e, 1, 9);
    ask.depth = 2;
    let first = e.node().spawner.remote_start(&ask, wall_ms()).unwrap();
    let p = e
        .node()
        .approvals
        .waiting()
        .into_iter()
        .find(|p| p.id == first.approval_id)
        .unwrap();
    // One start, no standing grant.
    let grant = v1::RemoteGrant::default();
    let sig = e.sign(&start_signed_message_v4(
        NODE,
        p.remote.as_ref().unwrap(),
        &p.id,
        true,
        &[],
        &[],
        &grant,
        &p.detail,
    ));
    e.client()
        .call(Cmd::ApprovalResolve(v1::ApprovalResolve {
            approval_id: p.id.clone(),
            approved: true,
            signer_device_id: DEVICE.into(),
            signature: sig,
            remote_grant: Some(grant),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let mut helper = String::new();
    wait_until("the helper started", || {
        for ev in e.node().events.events_after(0) {
            if let Some(Body::AgentStarted(st)) = ev.body {
                if st.parent_node_id == "mac" {
                    helper = st.agent_id;
                }
            }
        }
        !helper.is_empty()
    });
    let folder = agora_platform::canonicalize_plain(&e.folder)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let refused_at_the_limit = |e: &Env, what: &str| {
        let sock = e.node().mesh.socket_path(&AgentId::new(helper.clone()));
        wait_until("the helper's mesh socket", || {
            agora_platform::local_connect(&sock).is_ok()
        });
        let mut m = e.mcp(&helper);
        for (ask, args) in [
            (
                "remote",
                json!({"kind": "probe", "node": "gamma", "folder": "/srv/elsewhere"}),
            ),
            ("local", json!({"kind": "probe", "folder": folder})),
        ] {
            let id = m.call("agent_start", args);
            let (v, is_error) = m.result(id);
            assert!(is_error, "{what}, {ask} ask: {v}");
            assert_eq!(
                (
                    v["error"]["code"].as_str(),
                    v["error"]["params"]["rule"].as_str()
                ),
                (Some("mesh.helper_limit"), Some("depth")),
                "{what}, {ask} ask: {v}"
            );
        }
    };
    refused_at_the_limit(&e, "before the restart");
    e.restart();
    ready(e.node());
    if blank_agent {
        // An older ledger: the asking machine kept, its agent not.
        let file = e.root.join("data/sessions/ledger.json");
        let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        for entry in v["entries"].as_array_mut().unwrap() {
            if entry["agent_id"] == helper.as_str() {
                assert_eq!(entry["parent_node_id"], "mac");
                entry["parent_node_agent_id"] = json!("");
            }
        }
        std::fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
        e.restart();
        ready(e.node());
    }
    let mut c = e.client();
    wait_until("the helper resumed", || {
        match c
            .call(Cmd::AgentResume(v1::AgentResume {
                agent_id: helper.clone(),
                new_session: true,
                authorization: None,
            }))
            .unwrap()
        {
            Ok(_) => true,
            Err(err)
                if err.code == "agent.still_running" || err.code == "agent.not_interrupted" =>
            {
                false
            }
            Err(err) => panic!("resume refused: {err:?}"),
        }
    });
    refused_at_the_limit(&e, "resumed after the restart");
    assert!(
        e.node().approvals.waiting().is_empty(),
        "no card was raised for a person"
    );
}

#[test]
fn a_helper_started_from_another_machine_stays_at_the_limit_after_a_restart() {
    a_remote_helper_resumed_after_a_restart("remote-resumed", false);
}

#[test]
fn an_older_ledger_without_the_asking_agent_still_holds_it_at_the_limit() {
    a_remote_helper_resumed_after_a_restart("remote-resumed-old", true);
}

/// t-6088 B1c: a node whose `slow` kind is an adapter whose session's start answers 2 s late (writing its pid to `slow.pid` first),
/// with an owner's start grant covering it and `probe` in the folder; a `probe` parent running there.
fn slow_helper_env(name: &str) -> (Env, String, PathBuf, String) {
    let mut e = Env::new(name);
    let pid_file = e.root.join("slow.pid");
    std::fs::write(
        e.root.join("manifests/slow.toml"),
        format!(
            "kind = \"slow\"\ndisplay_name = \"Slow\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {}\n",
            serde_json::to_string(&[
                fake(),
                "--adapter".into(),
                "--slow-start".into(),
                format!("--pid-file={}", pid_file.display()),
            ])
            .unwrap()
        ),
    )
    .unwrap();
    let folder = e.folder.clone();
    let project = project_of(&e, &folder);
    keep_start_grant_of(
        &mut e,
        &project,
        &[&folder],
        3,
        "any",
        false,
        &["probe", "slow"],
    );
    let parent = e.launch(&folder, "probe");
    e.wait_running(&parent);
    (e, parent, pid_file, project)
}

/// The helper starting just now, once its adapter runs (its pid), and how long the lock was held at most through its handshake.
fn starting_helper(e: &Env, pid_file: &Path) -> (AgentId, u32, Duration) {
    let end = Instant::now() + Duration::from_secs(30);
    let helper = loop {
        if let Some(id) = e.node().supervisor.lock().unwrap().starting().pop() {
            break id;
        }
        assert!(Instant::now() < end, "the helper never began to start");
        std::thread::sleep(Duration::from_millis(5));
    };
    while !pid_file.exists() {
        assert!(Instant::now() < end, "the helper's adapter never ran");
        std::thread::sleep(Duration::from_millis(5));
    }
    let pid: u32 = std::fs::read_to_string(pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // Through its handshake (2 s): the lock is taken at once.
    let mut longest = Duration::ZERO;
    for _ in 0..10 {
        let at = Instant::now();
        let s = e.node().supervisor.lock().unwrap();
        longest = longest.max(at.elapsed());
        assert!(
            s.still_starting(&helper),
            "the helper was put back too soon"
        );
        drop(s);
        std::thread::sleep(Duration::from_millis(20));
    }
    (helper, pid, longest)
}

/// t-6088 B1c: a helper an agent starts (under the owner's start grant) runs its adapter's handshake with the supervisor's lock let
/// go. Its parent stopped meanwhile (alone): the helper's put-back finds the parent gone and ends it, so no helper runs under nothing.
#[test]
fn a_helpers_adapter_starts_without_the_lock_and_ends_when_its_parent_stopped_meanwhile() {
    if !supported() {
        return;
    }
    let (e, parent, pid_file, _) = slow_helper_env("helper-orphan");
    let (helper, pid, longest) = std::thread::scope(|s| {
        // Its parent's relay ends with the parent: the call's own answer is not waited for.
        let asking = s.spawn(|| {
            let mut m = e.mcp(&parent);
            let call = m.call("agent_start", json!({"kind": "slow"}));
            m.result(call)
        });
        let seen = starting_helper(&e, &pid_file);
        let stopped = e
            .client()
            .call(Cmd::AgentStop(v1::AgentStop {
                agent_id: parent.clone(),
                stop_helpers: false,
            }))
            .unwrap();
        assert!(stopped.is_ok(), "{stopped:?}");
        let _ = asking.join();
        seen
    });
    assert!(
        longest < Duration::from_millis(500),
        "the lock was held {longest:?} during the helper's handshake"
    );
    let end = Instant::now() + Duration::from_secs(20);
    while agora_platform::process_exists(pid) {
        assert!(
            Instant::now() < end,
            "the helper's adapter runs on without its parent"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!e.running(helper.as_str()));
    assert!(e.node().supervisor.lock().unwrap().starting().is_empty());
}

/// t-6088 B1c: the parent's stop with its helpers, while a helper's adapter starts: the stop finds the starting helper and waits for its
/// put-back, and when it answers that helper is ended too.
#[test]
fn a_parents_stop_with_its_helpers_waits_for_a_starting_helper_and_ends_it() {
    if !supported() {
        return;
    }
    let (e, parent, pid_file, _) = slow_helper_env("helper-stopped");
    let (helper, pid) = std::thread::scope(|s| {
        let asking = s.spawn(|| {
            let mut m = e.mcp(&parent);
            let call = m.call("agent_start", json!({"kind": "slow"}));
            m.result(call)
        });
        let (helper, pid, _) = starting_helper(&e, &pid_file);
        let stopped = e
            .client()
            .call(Cmd::AgentStop(v1::AgentStop {
                agent_id: parent.clone(),
                stop_helpers: true,
            }))
            .unwrap();
        assert!(stopped.is_ok(), "{stopped:?}");
        // Answered once the starting helper was put back (or ended): it is starting no more.
        assert!(!e.node().supervisor.lock().unwrap().still_starting(&helper));
        let _ = asking.join();
        (helper, pid)
    });
    let end = Instant::now() + Duration::from_secs(20);
    while agora_platform::process_exists(pid) {
        assert!(
            Instant::now() < end,
            "the helper's adapter runs on after its parent's stop"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!e.running(helper.as_str()));
}

/// t-6088 B1c: the owner's start grant ends while a helper it covered starts its adapter: the helper's put-back finds the grant gone and
/// refuses it (`agent.start_not_granted`, `ended`), its adapter ended, so nothing runs that the grant's end did not see.
#[test]
fn a_helper_whose_grant_ends_while_its_adapter_starts_is_refused_and_ended() {
    if !supported() {
        return;
    }
    let (e, parent, pid_file, project) = slow_helper_env("helper-grant-ended");
    let ((v, is_error), pid) = std::thread::scope(|s| {
        let asking = s.spawn(|| {
            let mut m = e.mcp(&parent);
            let call = m.call("agent_start", json!({"kind": "slow"}));
            m.result(call)
        });
        let (_, pid, _) = starting_helper(&e, &pid_file);
        e.node().spawner.start_grant_end(&project).unwrap();
        (asking.join().unwrap(), pid)
    });
    assert!(is_error, "{v}");
    assert_eq!(v["error"]["code"], "agent.start_not_granted", "{v}");
    assert_eq!(v["error"]["params"]["reason"], "ended", "{v}");
    let end = Instant::now() + Duration::from_secs(20);
    while agora_platform::process_exists(pid) {
        assert!(Instant::now() < end, "the refused helper's adapter runs on");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(e.running(&parent));
    assert!(e.node().supervisor.lock().unwrap().starting().is_empty());
}

/// t-10559: a malformed `agent_start`, `agent_wait` or `agent_output` argument is a tool error `mesh.bad_argument` naming it (a bare
/// JSON-RPC -32602 showed the calling agent only "error"), and no start request reaches the user.
#[test]
fn a_malformed_argument_is_refused_by_name_and_nothing_is_asked() {
    if !supported() {
        return;
    }
    let e = Env::new("badarg");
    let parent = e.launch(&e.folder, "probe");
    let mut m = e.mcp(&parent);
    let cases = [
        ("agent_start", json!({}), "kind"),
        ("agent_start", json!({"kind": 5}), "kind"),
        (
            "agent_start",
            json!({"kind": "probe", "prompt": 5}),
            "prompt",
        ),
        (
            "agent_start",
            json!({"kind": "probe", "folder": true}),
            "folder",
        ),
        ("agent_start", json!({"kind": "probe", "node": []}), "node"),
        (
            "agent_start",
            json!({"kind": "probe", "worktree": "yes"}),
            "worktree",
        ),
        (
            "agent_start",
            json!({"kind": "probe", "options": "skip-permissions"}),
            "options",
        ),
        (
            "agent_start",
            json!({"kind": "probe", "options": [1]}),
            "options",
        ),
        (
            "agent_start",
            json!({"kind": "probe", "settings": ["effort"]}),
            "settings",
        ),
        (
            "agent_start",
            json!({"kind": "probe", "settings": {"effort": 1}}),
            "settings",
        ),
        ("agent_wait", json!({"state": "idle"}), "agent_id"),
        (
            "agent_wait",
            json!({"agent_id": "x", "state": "asleep"}),
            "state",
        ),
        (
            "agent_wait",
            json!({"agent_id": "x", "state": "idle", "timeout_s": -1}),
            "timeout_s",
        ),
        ("agent_output", json!({}), "agent_id"),
        (
            "agent_output",
            json!({"agent_id": "x", "lines": "all"}),
            "lines",
        ),
    ];
    for (tool, args, name) in cases {
        let call = m.call(tool, args.clone());
        let (v, is_error) = m.result(call);
        assert!(is_error, "{tool} {args}: {v}");
        assert_eq!(
            v["error"]["code"], "mesh.bad_argument",
            "{tool} {args}: {v}"
        );
        assert_eq!(v["error"]["params"]["name"], name, "{tool} {args}: {v}");
    }
    assert!(
        e.node()
            .approvals
            .waiting()
            .into_iter()
            .all(|p| p.action != START_ACTION),
        "a malformed start asked the user"
    );
    // Control: a well-formed start is asked as usual.
    let _call = m.call(
        "agent_start",
        json!({"kind": "probe", "options": [], "settings": {}}),
    );
    let _ = e.request_of(&parent);
}
