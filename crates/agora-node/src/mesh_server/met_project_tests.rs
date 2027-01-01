//! t-19118: the hub's team and flow statements of a project this machine met after its node started (`NodeConfig::projects` names none),
//! on a real node: taken once an agent was started in a folder of it here, and again after a restart; never by the hub's word, by an
//! inspect, or by a start that was refused.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use agora_protocol::{Error, ErrorCode};

use super::hub_team::tests::{dir, flow_statement_in, grant_of, key, statement, trust, Dir};
use crate::control::Client;
use crate::daemon::{Node, NodeConfig};

const A: &str = "06ab78a2-d589-4494-8a79-4d505677ef3d";
const B: &str = "5b1f3c52-0000-4000-8000-000000019118";

fn id(uuid: &str) -> String {
    format!("id:{uuid}")
}

struct Stand {
    node: Option<Node>,
    cfg: NodeConfig,
    dir: Dir,
}

impl Stand {
    fn new(tag: &str, owner: &ring::signature::EcdsaKeyPair) -> Self {
        let dir = dir(&format!("met-{tag}"));
        let root = &dir.0;
        for d in ["manifests", "data"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        trust(&root.join("data"), "d1", owner);
        std::fs::write(
            root.join("manifests/chat.toml"),
            format!(
                "kind = \"chat\"\ndisplay_name = \"C\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\"]\n",
                crate::supervisor::fake_agent_bin::path()
            ),
        )
        .unwrap();
        let cfg = NodeConfig {
            resume_all: false,
            node_id: "n".into(),
            socket: root.join("n.sock"),
            data_dir: root.join("data"),
            worktree_root: root.join("wt"),
            manifests_dir: crate::supervisor::fake_agent_bin::guarded_manifests(
                root.join("manifests"),
            ),
            projects: vec![],
            limits: Default::default(),
        };
        let node = Some(Node::start(&cfg).unwrap());
        Self { node, cfg, dir }
    }

    fn restart(&mut self) {
        self.node = None;
        self.node = Some(Node::start(&self.cfg).unwrap());
    }

    fn mesh(&self) -> &super::MeshServer {
        &self.node.as_ref().unwrap().mesh
    }

    /// A folder whose portable id is `uuid`.
    fn folder(&self, name: &str, uuid: &str) -> PathBuf {
        let folder = self.dir.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        name_it(&folder, uuid);
        folder
    }

    fn call(&self, c: Cmd) -> Result<Ok_, v1::ErrorInfo> {
        Client::connect(&self.cfg.socket)
            .unwrap()
            .call(c)
            .unwrap()
            .map(|ok| ok.result.unwrap())
    }

    fn inspect(&self, folder: &Path) -> v1::DirectoryInfo {
        match self.call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: folder.to_string_lossy().into_owned(),
            ..Default::default()
        })) {
            Ok(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        }
    }

    fn launch(&self, info: &v1::DirectoryInfo, accept: bool) -> Result<Ok_, v1::ErrorInfo> {
        self.call(Cmd::AgentLaunch(v1::AgentLaunch {
            path: info.path.clone(),
            project_id: info.project_id.clone(),
            kind: "chat".into(),
            accept_identity_change: accept,
            ..Default::default()
        }))
    }

    /// The hub's statement of `project`'s team at `version`.
    fn stated(&self, project: &str, version: u64) -> Result<(), Error> {
        let mut s = statement(version, None);
        s.project_id = project.into();
        self.mesh().take_team_statement(&s).map(|_| ())
    }
}

fn name_it(folder: &Path, uuid: &str) {
    std::fs::write(
        folder.join(crate::directory::METADATA),
        format!("{{\"project_id\":\"{uuid}\"}}"),
    )
    .unwrap();
}

fn not_ours(r: Result<(), Error>, when: &str) {
    let e = r.expect_err(when);
    assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage, "{when}");
    assert_eq!(
        e.params.get("field"),
        Some(&agora_protocol::ParamValue::Str("project_id".into())),
        "{when}"
    );
}

fn supported() -> bool {
    agora_platform::LOCAL_SOCKETS_SUPPORTED
}

/// What a person saw: a project started from the window on a machine whose node already ran, its flow started, and no task ever given
/// there (`flow.not_enabled`), nor by a leader: the machine refused the hub's statement of the team, its grant and its flow.
#[test]
fn a_project_met_after_the_start_takes_the_hubs_team_grant_and_flow_also_after_a_restart() {
    if !supported() {
        return;
    }
    let owner = key();
    let mut s = Stand::new("taken", &owner);
    let p = id(A);
    let folder = s.folder("repo", A);
    not_ours(s.stated(&p, 1), "before anything of it is here");
    let info = s.inspect(&folder);
    assert_eq!(info.project_id, p);
    not_ours(s.stated(&p, 1), "a folder only looked at");
    s.launch(&info, false).unwrap();

    let now = crate::grants::now_ms();
    let hour = 60 * 60 * 1000;
    let mut team = statement(2, Some(grant_of(&owner, "d1", &p, 2, 2, &["give"])));
    team.project_id = p.clone();
    s.mesh().take_team_statement(&team).unwrap();
    let flow = flow_statement_in(&p, &owner, "d1", 2, b"format = 1\n", now + hour);
    let teams = s.mesh().hub_statements().unwrap();
    teams.take_flow(&flow, now).unwrap();
    assert_eq!(teams.grant_in_force(&p).map(|(_, g)| g.version), Some(2));
    assert_eq!(
        teams.shared_flow(&p).map(|f| f.statement),
        Some(flow.clone())
    );
    assert!(s.mesh().hub_writes_team(&p));
    not_ours(s.stated(&id(B), 1), "a project nobody started anything of");

    // The node starts again: nothing is started in the folder anew, as after an update of a machine whose flow already waits.
    s.restart();
    let kept = s.mesh().hub_statements().unwrap().kept(&p);
    assert_eq!(kept.map(|k| k.team_version), Some(2));
    s.stated(&p, 3).unwrap();
    s.mesh()
        .hub_statements()
        .unwrap()
        .take_flow(&flow, now)
        .unwrap();
    not_ours(s.stated(&id(B), 1), "after the restart");
}

/// An agent can write another identity into the folder it works in. A start there is refused until the owner accepts the change, and a
/// refused start makes nothing this machine's own; the owner's word does, and the project left counts until the node starts again.
#[test]
fn a_refused_start_makes_no_project_this_machines_own() {
    if !supported() {
        return;
    }
    let owner = key();
    let mut s = Stand::new("refused", &owner);
    let folder = s.folder("repo", A);
    s.launch(&s.inspect(&folder), false).unwrap();
    name_it(&folder, B);
    let info = s.inspect(&folder);
    assert_eq!(info.project_id, id(B));
    let e = s.launch(&info, false).unwrap_err();
    assert!(
        format!("{e:?}").contains("directory.identity_changed"),
        "{e:?}"
    );
    not_ours(
        s.stated(&id(B), 1),
        "refused before the folder was confirmed",
    );
    // A start that names another project than the folder's.
    let other = v1::DirectoryInfo {
        project_id: id(A),
        ..info.clone()
    };
    s.launch(&other, true).unwrap_err();
    not_ours(s.stated(&id(B), 1), "refused for another project");
    s.launch(&info, true).unwrap();
    s.stated(&id(B), 1).unwrap();
    s.stated(&id(A), 1).unwrap();
    s.restart();
    s.stated(&id(B), 2).unwrap();
    not_ours(s.stated(&id(A), 2), "no folder here is of it any more");
}
