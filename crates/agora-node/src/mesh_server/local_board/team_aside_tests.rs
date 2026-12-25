//! t-15500: what a store with a team row this node cannot read opens to.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::tests::{agent_in, fresh_dir};
use super::*;
use agora_core::team::specialists::{Assignment, Change, Definition};
use agora_core::team::{AgentIdentity, Role, TeamChange};
use agora_core::RunId;
use serde_json::json;

fn who(agent: &str, first: u8) -> AgentIdentity {
    AgentIdentity {
        node: agora_core::NodeId::new("n"),
        agent: AgentId::new(agent),
        first_run: RunId::new([first; 16]),
    }
}

fn open(dir: &Path) -> io::Result<Option<(LocalBoards, Mutex<Mesh>)>> {
    let mut mesh = Mesh::new(Limits::default());
    let configured = ["p".to_string(), "q".to_string()].into();
    Ok(
        LocalBoards::open_with(dir, "n", &configured, &mut mesh, true)?
            .map(|board| (board, Mutex::new(mesh))),
    )
}

fn stored(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap()
}

/// Writes the store in `dir` as `change` makes it, and returns its bytes.
fn write(dir: &Path, change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let mut store = stored(dir);
    change(&mut store);
    let bytes = serde_json::to_vec_pretty(&store).unwrap();
    std::fs::write(dir.join(FILE), &bytes).unwrap();
    bytes
}

fn row_of<'a>(
    store: &'a mut serde_json::Value,
    team: usize,
    agent: &str,
) -> &'a mut serde_json::Value {
    store["teams"][team]["members"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|m| m["agent"] == agent)
        .unwrap()
}

/// Gives an agent a role, bound to a run of its own.
fn give(
    t: &mut agora_core::team::TeamState,
    agent: &str,
    first: u8,
    role: Role,
) -> Result<agora_core::team::TeamApplied, agora_core::team::TeamError> {
    let change = TeamChange::SetRole {
        identity: who(agent, first),
        role: Some(role),
        run: Some(RunId::new([first + 100; 16])),
    };
    t.apply(t.version(), &change)
}

/// 56 cards and two teams, as this node writes them: `p` with a leader, a developer and a reviewer, `q` with a leader.
fn two_teams(dir: &Path) {
    let (mut board, mesh) = open(dir).unwrap().unwrap();
    {
        let mut m = mesh.lock().unwrap();
        m.register(agent_in("a", "p"));
        m.register(agent_in("z", "q"));
        for n in 0..56 {
            let by = if n % 2 == 0 { "a" } else { "z" };
            m.task_create(&AgentId::new(by), &format!("card {n}"), "", &[])
                .unwrap();
        }
        board.commit(&m).unwrap();
    }
    let roles = [
        ("p", "a", 1, Role::Leader),
        ("p", "b", 2, Role::Developer),
        ("p", "c", 3, Role::Reviewer),
        ("q", "z", 4, Role::Leader),
    ];
    for (project, agent, first, role) in roles {
        board
            .change_team(&mesh, project, |t| give(t, agent, first, role))
            .unwrap();
    }
}

fn cards(mesh: &Mutex<Mesh>) -> usize {
    mesh.lock().unwrap().export_tasks().1.len()
}

fn members(board: &LocalBoards, project: &str) -> Vec<(String, Role)> {
    board
        .team(project)
        .members()
        .map(|(id, m)| (id.agent.as_str().to_owned(), m.role))
        .collect()
}

fn copies(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.contains(".before-team-"))
        .collect();
    names.sort();
    names
}

/// What was set aside, as (project, member, field).
fn said(dir: &Path) -> Vec<(String, String, String)> {
    team_aside::kept(dir)
        .unwrap()
        .into_iter()
        .map(|(a, _)| (a.project, a.member, a.field))
        .collect()
}

fn one(project: &str, member: &str, field: &str) -> Vec<(String, String, String)> {
    vec![(project.into(), member.into(), field.into())]
}

/// A role a fork or a newer release wrote: all 56 cards and both teams come up, that member has no role, the store as it was stays beside
/// it byte for byte, and `agora doctor` names the project, the member and the field. Through restarts, a crash, and a store an earlier
/// release set aside whole.
#[test]
fn a_role_this_node_does_not_know_leaves_its_member_without_one_and_the_board_open() {
    let dir = fresh_dir("team-role");
    two_teams(&dir);
    let bytes = write(&dir, |s| row_of(s, 0, "b")["role"] = json!("architect"));
    let version = stored(&dir)["teams"][0]["version"].as_u64().unwrap();
    // As a release before this one left it: the whole store set aside.
    LocalBoards::quarantine(&dir).unwrap();

    let (board, mesh) = open(&dir).unwrap().expect("the board opens");
    assert_eq!(cards(&mesh), 56);
    assert_eq!(
        members(&board, "p"),
        [("a".into(), Role::Leader), ("c".into(), Role::Reviewer)]
    );
    assert_eq!(members(&board, "q"), [("z".into(), Role::Leader)]);
    assert_eq!(board.team("p").version(), version, "no change was made");
    let names = copies(&dir);
    assert_eq!(names.len(), 1);
    assert_eq!(std::fs::read(dir.join(&names[0])).unwrap(), bytes);
    assert_eq!(said(&dir), one("p", "b", "role"));
    let checks = crate::doctor::board_team_aside(&dir);
    assert_eq!(checks.len(), 1);
    assert_eq!(
        (checks[0].id, checks[0].detail.as_str()),
        ("board-team-aside", "p")
    );
    let arg = |name: &str| {
        let found = checks[0].args.iter().find(|(k, _)| *k == name);
        found.map(|(_, v)| v.clone()).unwrap()
    };
    assert_eq!((arg("member"), arg("field")), ("b".into(), "role".into()));
    assert_eq!(arg("path"), dir.join(&names[0]).display().to_string());

    // A restart reads the store this node wrote: nothing more is set aside, and the member can be given a role again.
    drop(board);
    let (mut board, mesh) = open(&dir).unwrap().unwrap();
    assert_eq!(
        (cards(&mesh), copies(&dir).len(), said(&dir).len()),
        (56, 1, 1)
    );
    board
        .change_team(&mesh, "p", |t| give(t, "b", 2, Role::Developer))
        .unwrap();
    assert_eq!(members(&board, "p").len(), 3);

    // A crash before the store was rewritten: the same store is read again, kept once and said once.
    std::fs::write(dir.join(FILE), &bytes).unwrap();
    let (board, _) = open(&dir).unwrap().unwrap();
    assert_eq!(members(&board, "p").len(), 2);
    assert_eq!((copies(&dir).len(), said(&dir).len()), (1, 1));
    // Another store at the same revision gets a copy of its own.
    std::fs::write(dir.join(FILE), &bytes).unwrap();
    write(&dir, |s| row_of(s, 1, "z")["role"] = json!("architect"));
    let (board, _) = open(&dir).unwrap().unwrap();
    assert!(members(&board, "q").is_empty());
    assert_eq!(copies(&dir).len(), 2);
}

/// Every other field of a member, a field this node does not know, and rows that cannot both hold.
#[test]
fn any_member_that_cannot_be_read_is_set_aside_alone() {
    type Change = fn(&mut serde_json::Value);
    let cases: [(&str, Change, &str, usize); 8] = [
        ("role is no text", |m| m["role"] = json!(7), "role", 2),
        (
            "no role",
            |m| drop(m.as_object_mut().unwrap().remove("role")),
            "role",
            2,
        ),
        ("node", |m| m["node"] = json!(""), "node", 2),
        (
            "first run",
            |m| m["first_run"] = json!("XY"),
            "first_run",
            2,
        ),
        ("binding", |m| m["binding"] = json!("XY"), "binding", 2),
        (
            "a field of its own",
            |m| m["badge"] = json!("gold"),
            "badge",
            2,
        ),
        // Two leaders: neither is known to be the right one.
        ("two leaders", |m| m["role"] = json!("leader"), "role", 1),
        ("not a row", |m| *m = json!("b"), "members", 2),
    ];
    for (name, change, field, left) in cases {
        let dir = fresh_dir(&format!("team-{}", name.replace(' ', "-")));
        two_teams(&dir);
        write(&dir, |s| change(row_of(s, 0, "b")));
        let (board, mesh) = open(&dir).unwrap().unwrap_or_else(|| panic!("{name}"));
        assert_eq!(cards(&mesh), 56, "{name}");
        assert_eq!(members(&board, "p").len(), left, "{name}");
        assert_eq!(members(&board, "q").len(), 1, "{name}");
        assert!(
            said(&dir).iter().all(|(p, _, f)| p == "p" && f == field),
            "{name}: {:?}",
            said(&dir)
        );
        assert_eq!(said(&dir).len(), 3 - left, "{name}");
    }
}

/// A part of the team itself: the members stay. A team that says no project or version is set aside whole, the other team stays.
#[test]
fn a_part_of_a_team_that_cannot_be_read_leaves_its_members() {
    type Change = fn(&mut serde_json::Value);
    let cases: [(&str, Change, &str, usize); 7] = [
        ("grant", |t| t["grant"] = json!("00"), "grant", 3),
        ("flow", |t| t["flow"] = json!("zz"), "flow", 3),
        (
            "specialists",
            |t| t["specialists"] = json!("00"),
            "specialists",
            3,
        ),
        ("motto", |t| t["motto"] = json!("onwards"), "motto", 3),
        ("members", |t| t["members"] = json!({"a": 1}), "members", 0),
        ("version", |t| t["version"] = json!("three"), "version", 0),
        (
            "project",
            |t| t["project"] = json!("elsewhere"),
            "project",
            0,
        ),
    ];
    for (name, change, field, left) in cases {
        let dir = fresh_dir(&format!("team-part-{name}"));
        two_teams(&dir);
        write(&dir, |s| change(&mut s["teams"][0]));
        let (board, mesh) = open(&dir).unwrap().unwrap_or_else(|| panic!("{name}"));
        assert_eq!(cards(&mesh), 56, "{name}");
        assert_eq!(
            (members(&board, "p").len(), members(&board, "q").len()),
            (left, 1),
            "{name}"
        );
        let project = if name == "project" { "elsewhere" } else { "p" };
        assert_eq!(said(&dir), one(project, "", field), "{name}");
        assert_eq!(
            crate::doctor::board_team_aside(&dir)[0].id,
            "board-team-part-aside"
        );
        drop(board);
        assert!(open(&dir).unwrap().is_some(), "{name}: read again");
        assert_eq!(copies(&dir).len(), 1, "{name}");
    }
}

/// What the machine's specialists say stays when a member assigned to one is set aside: only that member's assignment goes.
#[test]
fn a_member_set_aside_takes_its_assignment_and_not_the_specialists() {
    let dir = fresh_dir("team-specialist");
    two_teams(&dir);
    let (mut board, mesh) = open(&dir).unwrap().unwrap();
    let run = RunId::new([102; 16]);
    let define = Change::Create(Definition {
        name: "UX".into(),
        icon: "palette".into(),
        base: Role::Developer,
        instructions: "Test keyboard access".into(),
    });
    board
        .change_team(&mesh, "p", |t| t.apply_specialist(t.version(), define))
        .unwrap();
    board
        .change_team(&mesh, "p", |t| {
            let role = t.definitions().next().unwrap().0;
            t.apply_specialist(
                t.version(),
                Change::Assign(who("b", 2), Assignment { run, role }),
            )
        })
        .unwrap();
    drop(board);
    write(&dir, |s| row_of(s, 0, "b")["role"] = json!("architect"));
    let (board, _) = open(&dir).unwrap().unwrap();
    assert_eq!(members(&board, "p").len(), 2);
    assert_eq!(board.team("p").definitions().count(), 1);
    assert_eq!(said(&dir), one("p", "b", "role"));
}

/// A flow whose run cannot be read goes with it (started anew it would have its whole budget again); the other flow stays, and the store's
/// version is one that asks for nothing that is gone.
#[test]
fn a_flow_without_its_run_is_set_aside_and_the_other_stays() {
    let dir = fresh_dir("team-flow");
    two_teams(&dir);
    let (mut board, mesh) = open(&dir).unwrap().unwrap();
    for name in ["bugs", "features"] {
        let version = board.team("p").version() + 1;
        let flow = name.as_bytes().to_vec();
        let kept = crate::mesh_server::team_writer::flow_of(&agora_protocol::v1::FlowStatement {
            project_id: "p".into(),
            name: name.into(),
            team_version: version,
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            expires_at_ms: u64::MAX,
            ..Default::default()
        })
        .unwrap();
        let sha256 = kept.sha256;
        let runs = board.flows.entry("p".into()).or_default();
        runs.insert(sha256, flows::FlowRuntime::enabled(sha256));
        let add = TeamChange::FlowAdd {
            flow: kept,
            ended: Vec::new(),
        };
        board
            .change_team(&mesh, "p", |t| t.apply(version - 1, &add))
            .unwrap();
    }
    drop(board);
    assert_eq!(stored(&dir)["version"], VERSION_8);
    write(&dir, |s| s["flows"][0]["state"] = json!("dreaming"));
    let (board, _) = open(&dir).unwrap().unwrap();
    assert_eq!(
        (members(&board, "p").len(), board.team("p").flows().len()),
        (3, 1)
    );
    let fields: Vec<String> = said(&dir).into_iter().map(|(_, _, f)| f).collect();
    assert_eq!(fields, ["flows", "flow"]);
    drop(board);
    assert_eq!(stored(&dir)["version"], VERSION_5);
    assert!(open(&dir).unwrap().is_some());
}

/// The store is never rewritten without what it held when that cannot be kept: the board refuses for this run and the store stays as it
/// is. A store that is damaged elsewhere is refused as before.
#[test]
fn a_team_row_that_cannot_be_kept_leaves_the_store_as_it_is() {
    let dir = fresh_dir("team-not-kept");
    two_teams(&dir);
    let bytes = write(&dir, |s| row_of(s, 0, "b")["role"] = json!("architect"));
    std::fs::create_dir(dir.join(team_aside::FILE)).unwrap();
    let refused = open(&dir).err().unwrap();
    assert!(AsideNotKept::of(&refused).is_some_and(|r| r.projects.contains("p")));
    assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), bytes);
    assert_eq!(
        crate::doctor::board_team_aside(&dir)[0].id,
        "board-team-aside-unreadable"
    );
    std::fs::remove_dir(dir.join(team_aside::FILE)).unwrap();
    assert!(open(&dir).unwrap().is_some());

    write(&dir, |s| {
        row_of(s, 0, "c")["role"] = json!("architect");
        s["version"] = json!(99);
    });
    assert_eq!(open(&dir).err().unwrap().kind(), io::ErrorKind::InvalidData);
}
