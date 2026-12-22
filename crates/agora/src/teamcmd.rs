//! `agora team show|lead|role|unbind` (ADR-0155 slice 1, t-2158): the roles of a project's agents, the same team and the same
//! commands as the window's Team view (ADR-0155 point 10).
//!
//! It runs on the hub's machine, as its owner, like `agora pair`: one hub session reads the first snapshot and sends the change.
//! - The team comes from `Snapshot.team`, which lists assigned roles only. A project nobody has a role in has no entry; its version
//!   is 0, which the writer accepts only while the project has no team yet.
//! - Which agent: `MACHINE/AGENT_ID`. Its durable identity is the member's when it holds a role, else the owner snapshot's
//!   `AgentSnapshot.first_run_id`. When both are known they must agree (an id another agent had before is refused). The first run is
//!   never inferred from the current `run_id`.
//! - Every change carries the version it read. A writer that moved on refuses with its own code; the CLI prints it and never retries,
//!   so two windows never race.
//! - This path needs the hub. The project's board writer and the agents' own tools keep working without it.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_i18n::{key, Arg};
use agora_protocol::v1::{self, command_ok, command_request::Command as Cmd, param_value::Value};
use agora_tui::client::{ClientError, Hub, Session, Update};

use crate::hubcli::{hub_dir, own_hub_addr, DEFAULT_LISTEN};
use crate::{out_line, Opts, Say};

/// How long the first snapshot and the writer's answer may take.
const WAIT: Duration = Duration::from_secs(15);

/// The words the CLI takes for a role. `none` clears it.
fn role_of(word: &str) -> Option<Option<v1::TeamRole>> {
    Some(Some(match word {
        "leader" => v1::TeamRole::Leader,
        "developer" => v1::TeamRole::Developer,
        "reviewer" => v1::TeamRole::Reviewer,
        "communications" => v1::TeamRole::Communications,
        "board_keeper" => v1::TeamRole::BoardKeeper,
        "none" => return Some(None),
        _ => return None,
    }))
}

/// The word `show` prints for a role: machine data for scripts, never translated (like the states of `agent list`).
fn role_word(role: v1::TeamRole) -> &'static str {
    match role {
        v1::TeamRole::Leader => "leader",
        v1::TeamRole::Developer => "developer",
        v1::TeamRole::Reviewer => "reviewer",
        v1::TeamRole::Communications => "communications",
        v1::TeamRole::BoardKeeper => "board_keeper",
        v1::TeamRole::Unspecified => "none",
    }
}

/// `MACHINE/AGENT_ID`, both parts non-empty.
fn parse_agent(s: &str) -> Option<(&str, &str)> {
    let (node, id) = s.split_once('/')?;
    (!node.is_empty() && !id.is_empty() && !id.contains('/')).then_some((node, id))
}

/// What a command line asks for.
#[derive(Debug, PartialEq)]
enum Ask<'a> {
    Show(&'a str),
    /// A role (`None` clears it) for an agent of a project.
    Role(&'a str, (&'a str, &'a str), Option<v1::TeamRole>),
    Unbind(&'a str, (&'a str, &'a str)),
}

/// A message to say: its Fluent key and arguments.
type Said = (&'static str, Vec<(&'static str, Arg)>);

/// The command line's request, or what to say when it is not understood.
fn parse<'a>(op: &str, args: &'a [String]) -> Result<Ask<'a>, Said> {
    let bad = || (key!("cli-bad-arguments"), Vec::new());
    let args: Vec<&'a str> = args.iter().map(String::as_str).collect();
    match (op, args.as_slice()) {
        ("show", [p]) => Ok(Ask::Show(p)),
        ("lead", [p, a]) => Ok(Ask::Role(
            p,
            parse_agent(a).ok_or_else(bad)?,
            Some(v1::TeamRole::Leader),
        )),
        ("role", [p, a, r]) => {
            let agent = parse_agent(a).ok_or_else(bad)?;
            let role = role_of(r).ok_or_else(|| {
                (
                    key!("cli-team-bad-role"),
                    vec![("role", Arg::Str((*r).to_string()))],
                )
            })?;
            Ok(Ask::Role(p, agent, role))
        }
        ("unbind", [p, a]) => Ok(Ask::Unbind(p, parse_agent(a).ok_or_else(bad)?)),
        _ => Err(bad()),
    }
}

/// t-6375 (RM-66): the project's team the change goes to, as the window picks it: the one `machine` writes as its own board when the
/// snapshot holds it (the hub forwards the change there, even when it has a board of the project too), else the hub's (no writer).
/// With no machine named (`show`), a machine's own one first: that is the team the window shows.
fn team_of<'a>(
    snapshot: &'a v1::Snapshot,
    project_id: &str,
    machine: &str,
) -> Option<&'a v1::ProjectTeam> {
    let of_project = || {
        snapshot
            .team
            .iter()
            .filter(move |t| agora_core::same_project(&t.project_id, project_id))
    };
    let mine = |t: &&v1::ProjectTeam| {
        !t.local_board_node_id.is_empty()
            && (machine.is_empty() || t.local_board_node_id == machine)
    };
    of_project()
        .find(mine)
        .or_else(|| of_project().find(|t| t.local_board_node_id.is_empty()))
}

/// Leave the target empty so the hub routes the change to the project's board writer. It answers for its shared boards itself
/// (ADR-0155, t-2931), and routes a node-local team's change to the agent's machine (t-2125).
fn writer_target(_team: Option<&v1::ProjectTeam>) -> String {
    String::new()
}

/// The running hub, as its owner (the hub folder's owner token, as `agora pair` reads it).
pub(crate) fn connect(say: &Say, o: &Opts) -> Result<Session, ExitCode> {
    connect_for(say, o, key!("cli-team-no-hub"))
}

pub(crate) fn connect_for(say: &Say, o: &Opts, missing: &str) -> Result<Session, ExitCode> {
    let dir = hub_dir(o);
    let file = |name: &str, max: u64| {
        agora_platform::read_small_regular_file_no_follow(&dir.join(name), max)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let (Some(token), Some(ca_pem)) = (file("token", 4096), file("ca.pem", 64 * 1024)) else {
        say.err(missing, &[("dir", dir.display().to_string().into())]);
        return Err(ExitCode::from(1));
    };
    let addr = own_hub_addr(&dir).unwrap_or_else(|| DEFAULT_LISTEN.to_string());
    Session::connect(&Hub { addr, ca_pem }, token.trim()).map_err(|e| {
        say.err(
            key!("cli-team-hub-unreachable"),
            &[("reason", reason(&e).into())],
        );
        ExitCode::from(1)
    })
}

/// A stable word for why the hub could not be used, printed in the sentence as data (never Rust's own text).
fn reason(e: &ClientError) -> &'static str {
    match e {
        ClientError::Unreachable | ClientError::NoRoute => "unreachable",
        ClientError::Refused => "refused",
        ClientError::TooMany => "too_many",
    }
}

/// The hub's first snapshot (its `Welcome`, which says what it supports, comes before it).
pub(crate) fn first_snapshot(session: &mut Session) -> Option<v1::Snapshot> {
    let start = Instant::now();
    loop {
        let left = WAIT.checked_sub(start.elapsed())?;
        match session.next(left) {
            Update::Snapshot(s) => return Some(*s),
            Update::Closed => return None,
            Update::Changed | Update::Quiet => {}
        }
    }
}

pub(crate) fn team(say: &Say, o: &Opts, op: &str) -> ExitCode {
    let ask = match parse(op, &o.positional) {
        Ok(ask) => ask,
        Err((id, args)) => {
            say.err(id, &args);
            if id == key!("cli-bad-arguments") {
                say.usage_error();
            }
            return ExitCode::from(2);
        }
    };
    let mut session = match connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let Some(snapshot) = first_snapshot(&mut session) else {
        say.err(
            key!("cli-team-hub-unreachable"),
            &[("reason", "no_snapshot".into())],
        );
        return ExitCode::from(1);
    };
    if !session.supports(agora_protocol::handshake::TEAM_V1) {
        say.err(key!("cli-team-not-supported"), &[]);
        return ExitCode::from(1);
    }
    let project = match &ask {
        Ask::Show(p) | Ask::Role(p, ..) | Ask::Unbind(p, _) => *p,
    };
    let project_id = agora_core::fold_project_id(project);
    let machine = match &ask {
        Ask::Role(_, (node, _), _) | Ask::Unbind(_, (node, _)) => *node,
        Ask::Show(_) => "",
    };
    let team = team_of(&snapshot, project_id.as_ref(), machine);
    if let Ask::Show(_) = ask {
        return show(say, o, &snapshot, project_id.as_ref(), team);
    }
    let Some(cmd) = change(&snapshot, project_id.as_ref(), team, &ask) else {
        let (node, id) = match &ask {
            Ask::Role(_, a, _) | Ask::Unbind(_, a) => *a,
            Ask::Show(_) => ("", ""),
        };
        say.err(
            key!("cli-team-not-eligible"),
            &[
                ("agent", format!("{node}/{id}").into()),
                ("project", project.into()),
            ],
        );
        return ExitCode::from(1);
    };
    match session.command_info(&writer_target(team), cmd, WAIT) {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::Team(after)),
        }) => {
            done(say, project, &ask, after.team_version);
            ExitCode::SUCCESS
        }
        Ok(_) => {
            say.remote_error(&v1::ErrorInfo {
                code: "protocol.invalid_message".into(),
                ..Default::default()
            });
            ExitCode::from(1)
        }
        Err(e) => {
            // t-2982: the writer's refusals of a team change in the window's words (`teamRefusal`, apps/web); any other code is worded
            // in Fluent like any other. The code stays on the line.
            match refusal(&e) {
                Some(id) => {
                    let (node, agent) = match &ask {
                        Ask::Role(_, a, _) | Ask::Unbind(_, a) => *a,
                        Ask::Show(_) => ("", ""),
                    };
                    let args = [
                        ("agent", Arg::Str(format!("{node}/{agent}"))),
                        ("project", Arg::Str(project.to_string())),
                    ];
                    say.err(
                        key!("cli-error"),
                        &[
                            ("code", e.code.as_str().into()),
                            ("message", say.text(id, &args).into()),
                        ],
                    );
                }
                None => say.remote_error(&e),
            }
            ExitCode::from(1)
        }
    }
}

/// The sentence for a writer's refusal of a team change (the node's or the hub's writer), by its stable code and field, as the window
/// words it; `None` for a code the CLI words like any other.
pub(crate) fn refusal(e: &v1::ErrorInfo) -> Option<&'static str> {
    let field = match e.params.get("field").and_then(|v| v.value.as_ref()) {
        Some(Value::Str(field)) => field.as_str(),
        _ => "",
    };
    match (e.code.as_str(), field) {
        // The spec words it `team_version`; the message's own field is `expected_team_version`.
        ("protocol.invalid_message", "team_version" | "expected_team_version") => {
            Some(key!("cli-team-refused-changed"))
        }
        ("protocol.invalid_message", "expected_run_id" | "expected_bound_run_id") => {
            Some(key!("cli-team-refused-run"))
        }
        // The writer does not know the agent or it is in another project, or its node never vouched for that first run.
        ("protocol.invalid_message", "agent" | "node_id" | "agent_id" | "first_run_id") => {
            Some(key!("cli-team-refused-agent"))
        }
        ("protocol.invalid_message", "change") => Some(key!("cli-team-refused-unchanged")),
        // The machine does not keep this project's team: the project is not one of its, or its board became the hub's to write
        // (shared) meanwhile; the code does not say which (t-6016).
        ("protocol.invalid_message", "project_id") => Some(key!("cli-team-refused-project")),
        ("team.joining", _) => Some(key!("cli-team-refused-moving")),
        _ => None,
    }
}

/// Whether the hub snapshot's agent is `node`'s `id`. The snapshot keys an agent hub-wide as `NODE/AGENT`
/// (`agora_hub::projection::qualified`), while a team identity and the command line keep the local id.
fn is_agent(s: &v1::AgentSnapshot, node: &str, id: &str) -> bool {
    s.node_id == node && agora_hub::projection::split_key(&s.agent_id) == Some((node, id))
}

/// The change to send, or `None` when the agent cannot be named in this project (no durable identity, or one that disagrees).
fn change(
    snapshot: &v1::Snapshot,
    project_id: &str,
    team: Option<&v1::ProjectTeam>,
    ask: &Ask<'_>,
) -> Option<Cmd> {
    let (node, id) = match ask {
        Ask::Role(_, a, _) | Ask::Unbind(_, a) => *a,
        Ask::Show(_) => return None,
    };
    let (version, members) = team.map_or((0, &[][..]), |t| (t.team_version, &t.members[..]));
    let member = members.iter().find(|m| {
        m.agent
            .as_ref()
            .is_some_and(|a| a.node_id == node && a.agent_id == id)
    });
    let running = snapshot.agents.iter().find(|a| is_agent(a, node, id));
    let proven = running.filter(|a| !a.first_run_id.is_empty());
    let identity = match (member.and_then(|m| m.agent.clone()), proven) {
        (Some(m), Some(a)) if m.first_run_id != a.first_run_id => return None,
        (Some(m), _) => m,
        (None, Some(a)) => v1::TeamAgentIdentity {
            node_id: node.to_string(),
            agent_id: id.to_string(),
            first_run_id: a.first_run_id.clone(),
        },
        (None, None) => return None,
    };
    // The live run of this same agent, to bind; empty when it does not run.
    let live = proven
        .filter(|a| a.running && a.first_run_id == identity.first_run_id)
        .map(|a| a.run_id.clone())
        .unwrap_or_default();
    Some(match ask {
        Ask::Role(_, _, Some(role)) => Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project_id.to_string(),
            expected_team_version: version,
            agent: Some(identity),
            expected_run_id: live,
            change: Some(v1::team_role_set::Change::Role(*role as i32)),
        }),
        Ask::Role(_, _, None) => Cmd::TeamRoleSet(v1::TeamRoleSet {
            project_id: project_id.to_string(),
            expected_team_version: version,
            agent: Some(identity),
            expected_run_id: Vec::new(),
            change: Some(v1::team_role_set::Change::Clear(true)),
        }),
        // Only a role holder has a run bound to unbind.
        Ask::Unbind(..) => Cmd::TeamUnbind(v1::TeamUnbind {
            project_id: project_id.to_string(),
            expected_team_version: version,
            agent: Some(identity),
            expected_bound_run_id: member?.bound_run_id.clone(),
        }),
        Ask::Show(_) => return None,
    })
}

fn done(say: &Say, project: &str, ask: &Ask<'_>, version: u64) {
    let version = Arg::Str(version.to_string());
    let (id, agent, role) = match ask {
        Ask::Role(_, (n, a), Some(v1::TeamRole::Leader)) => {
            (key!("cli-team-lead-done"), format!("{n}/{a}"), None)
        }
        Ask::Role(_, (n, a), Some(r)) => (
            key!("cli-team-role-done"),
            format!("{n}/{a}"),
            Some(role_word(*r)),
        ),
        Ask::Role(_, (n, a), None) => (key!("cli-team-role-cleared"), format!("{n}/{a}"), None),
        Ask::Unbind(_, (n, a)) => (key!("cli-team-unbind-done"), format!("{n}/{a}"), None),
        Ask::Show(_) => return,
    };
    let mut args = vec![
        ("agent", Arg::Str(agent)),
        ("project", Arg::Str(project.to_string())),
        ("version", version),
    ];
    if let Some(r) = role {
        args.push(("role", Arg::Str(r.to_string())));
    }
    say.out(id, &args);
}

/// One line of `show`.
#[derive(Debug, PartialEq)]
struct Row {
    role: v1::TeamRole,
    agent: String,
    /// `bound`, `not_bound`, `not_running` or `offline`.
    binding: &'static str,
}

/// The project's role holders, the leader first, then by role and agent.
fn rows(snapshot: &v1::Snapshot, team: Option<&v1::ProjectTeam>) -> Vec<Row> {
    let mut rows: Vec<Row> = team
        .map(|t| &t.members[..])
        .unwrap_or_default()
        .iter()
        .filter_map(|m| {
            let a = m.agent.as_ref()?;
            let role = m.role();
            (role != v1::TeamRole::Unspecified).then_some(())?;
            let online = snapshot
                .nodes
                .iter()
                .any(|n| n.node_id == a.node_id && n.online);
            let runs = snapshot.agents.iter().any(|s| {
                is_agent(s, &a.node_id, &a.agent_id) && s.running && s.run_id == m.bound_run_id
            });
            let binding = if m.bound_run_id.is_empty() {
                "not_bound"
            } else if !online {
                "offline"
            } else if runs {
                "bound"
            } else {
                "not_running"
            };
            Some(Row {
                role,
                agent: format!("{}/{}", a.node_id, a.agent_id),
                binding,
            })
        })
        .collect();
    rows.sort_by(|a, b| (a.role as i32, &a.agent).cmp(&(b.role as i32, &b.agent)));
    rows
}

fn show(
    say: &Say,
    o: &Opts,
    snapshot: &v1::Snapshot,
    project_id: &str,
    team: Option<&v1::ProjectTeam>,
) -> ExitCode {
    let version = team.map_or(0, |t| t.team_version);
    let rows = rows(snapshot, team);
    if o.json {
        let members: Vec<serde_json::Value> = rows
            .iter()
            .map(|r| serde_json::json!({"role": role_word(r.role), "agent": r.agent, "binding": r.binding}))
            .collect();
        out_line(
            &serde_json::json!({"project_id": project_id, "version": version, "members": members})
                .to_string(),
        );
    } else {
        out_line(&format!("version\t{version}"));
        for r in &rows {
            if !out_line(&format!(
                "{}\t{}\t{}",
                role_word(r.role),
                r.agent,
                r.binding
            )) {
                break;
            }
        }
    }
    if rows.is_empty() {
        say.err(key!("cli-team-empty"), &[]);
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| (*s).to_string()).collect()
    }

    fn agent(node: &str, id: &str, first: u8, run: u8, running: bool) -> v1::AgentSnapshot {
        v1::AgentSnapshot {
            node_id: node.into(),
            // The hub-wide key, as the hub's snapshot carries it.
            agent_id: format!("{node}/{id}"),
            first_run_id: if first == 0 {
                Vec::new()
            } else {
                vec![first; 16]
            },
            run_id: if run == 0 { Vec::new() } else { vec![run; 16] },
            running,
            ..Default::default()
        }
    }

    fn member(node: &str, id: &str, first: u8, role: v1::TeamRole, bound: u8) -> v1::TeamMember {
        v1::TeamMember {
            agent: Some(v1::TeamAgentIdentity {
                node_id: node.into(),
                agent_id: id.into(),
                first_run_id: vec![first; 16],
            }),
            role: role as i32,
            bound_run_id: if bound == 0 {
                Vec::new()
            } else {
                vec![bound; 16]
            },
        }
    }

    #[test]
    fn a_writers_refusal_reads_as_the_window_words_it() {
        let refused = |code: &str, field: Option<&str>| {
            let mut e = v1::ErrorInfo {
                code: code.into(),
                ..Default::default()
            };
            if let Some(field) = field {
                e.params.insert(
                    "field".into(),
                    v1::ParamValue {
                        value: Some(Value::Str(field.into())),
                    },
                );
            }
            refusal(&e)
        };
        let invalid = |field| refused("protocol.invalid_message", Some(field));
        assert_eq!(invalid("team_version"), Some("cli-team-refused-changed"));
        assert_eq!(
            invalid("expected_team_version"),
            Some("cli-team-refused-changed")
        );
        assert_eq!(invalid("expected_run_id"), Some("cli-team-refused-run"));
        assert_eq!(
            invalid("expected_bound_run_id"),
            Some("cli-team-refused-run")
        );
        assert_eq!(invalid("agent"), Some("cli-team-refused-agent"));
        assert_eq!(invalid("first_run_id"), Some("cli-team-refused-agent"));
        assert_eq!(invalid("change"), Some("cli-team-refused-unchanged"));
        assert_eq!(invalid("project_id"), Some("cli-team-refused-project"));
        assert_eq!(
            refused("team.joining", None),
            Some("cli-team-refused-moving")
        );
        // Anything else is worded like any other refusal.
        assert_eq!(invalid("role"), None);
        assert_eq!(refused("protocol.invalid_message", None), None);
        assert_eq!(refused("node.offline", None), None);
    }

    #[test]
    fn command_lines_are_read_and_a_wrong_one_is_refused() {
        let a = words(&["p", "mac/agent-3"]);
        assert_eq!(
            parse("lead", &a),
            Ok(Ask::Role(
                "p",
                ("mac", "agent-3"),
                Some(v1::TeamRole::Leader)
            ))
        );
        let r = words(&["p", "mac/agent-3", "none"]);
        assert_eq!(
            parse("role", &r),
            Ok(Ask::Role("p", ("mac", "agent-3"), None))
        );
        let bad = words(&["p", "mac/agent-3", "boss"]);
        assert_eq!(
            parse("role", &bad).unwrap_err().0,
            key!("cli-team-bad-role")
        );
        for (op, w) in [
            ("lead", &["p", "agent-3"][..]),
            ("unbind", &["p", "mac/a/b"]),
            ("show", &[]),
        ] {
            assert_eq!(
                parse(op, &words(w)).unwrap_err().0,
                key!("cli-bad-arguments"),
                "{op} {w:?}"
            );
        }
    }

    /// t-6375 (RM-66): a project whose machine still writes its board as its own while the hub has a copy too: a change for that
    /// machine's agent reads the machine's team and version, which the hub forwards it to; `show` shows the machine's, as the window.
    #[test]
    fn the_team_a_machine_writes_is_the_one_read_beside_the_hubs_copy() {
        let team = |writer: &str, version: u64| v1::ProjectTeam {
            project_id: "p".into(),
            local_board_node_id: writer.into(),
            team_version: version,
            ..Default::default()
        };
        let snap = v1::Snapshot {
            team: vec![team("", 9), team("rm-three", 0), team("other", 4)],
            ..Default::default()
        };
        let version = |machine: &str| team_of(&snap, "p", machine).map(|t| t.team_version);
        assert_eq!(
            version("rm-three"),
            Some(0),
            "the writer's own, not the hub's 9"
        );
        assert_eq!(
            version("mac"),
            Some(9),
            "a machine with no board of its own: the hub's"
        );
        assert_eq!(version(""), Some(0), "show: a machine's own first");
        let hub_only = v1::Snapshot {
            team: vec![team("", 9)],
            ..Default::default()
        };
        assert_eq!(
            team_of(&hub_only, "p", "rm-three").map(|t| t.team_version),
            Some(9)
        );
        assert!(team_of(&hub_only, "q", "").is_none());
    }

    #[test]
    fn a_first_assignment_names_the_agent_by_its_first_run_and_expects_a_blank_team() {
        let snap = v1::Snapshot {
            agents: vec![agent("mac", "agent-3", 7, 9, true)],
            ..Default::default()
        };
        let ask = Ask::Role("p", ("mac", "agent-3"), Some(v1::TeamRole::Leader));
        let Some(Cmd::TeamRoleSet(set)) = change(&snap, "p", None, &ask) else {
            panic!("no change");
        };
        assert_eq!(set.expected_team_version, 0);
        assert_eq!(set.agent.unwrap().first_run_id, vec![7; 16]);
        assert_eq!(set.expected_run_id, vec![9; 16]);
    }

    #[test]
    fn an_agent_without_a_proven_first_run_or_with_another_one_is_not_named() {
        let unproven = v1::Snapshot {
            agents: vec![agent("mac", "agent-3", 0, 9, true)],
            ..Default::default()
        };
        let ask = Ask::Role("p", ("mac", "agent-3"), Some(v1::TeamRole::Reviewer));
        assert!(change(&unproven, "p", None, &ask).is_none());
        // agent-3 held a role, and the agent-3 running now is another agent (another first run).
        let team = v1::ProjectTeam {
            project_id: "p".into(),
            team_version: 4,
            members: vec![member("mac", "agent-3", 1, v1::TeamRole::Reviewer, 0)],
            ..Default::default()
        };
        let reused = v1::Snapshot {
            agents: vec![agent("mac", "agent-3", 7, 9, true)],
            ..Default::default()
        };
        assert!(change(&reused, "p", Some(&team), &ask).is_none());
    }

    #[test]
    fn clearing_and_unbinding_carry_the_version_read_and_unbinding_needs_a_role() {
        let team = v1::ProjectTeam {
            project_id: "p".into(),
            team_version: 4,
            members: vec![member("mac", "agent-3", 7, v1::TeamRole::Developer, 9)],
            ..Default::default()
        };
        // The holder is gone from the snapshot; its member identity is enough to clear or unbind it.
        let snap = v1::Snapshot::default();
        let clear = Ask::Role("p", ("mac", "agent-3"), None);
        let Some(Cmd::TeamRoleSet(set)) = change(&snap, "p", Some(&team), &clear) else {
            panic!("no clear");
        };
        assert_eq!(set.expected_team_version, 4);
        assert_eq!(set.change, Some(v1::team_role_set::Change::Clear(true)));
        assert!(set.expected_run_id.is_empty());
        let unbind = Ask::Unbind("p", ("mac", "agent-3"));
        let Some(Cmd::TeamUnbind(u)) = change(&snap, "p", Some(&team), &unbind) else {
            panic!("no unbind");
        };
        assert_eq!(
            (u.expected_team_version, u.expected_bound_run_id),
            (4, vec![9; 16])
        );
        let running = v1::Snapshot {
            agents: vec![agent("mac", "agent-4", 5, 6, true)],
            ..Default::default()
        };
        assert!(change(
            &running,
            "p",
            Some(&team),
            &Ask::Unbind("p", ("mac", "agent-4"))
        )
        .is_none());
    }

    #[test]
    fn agents_are_found_by_the_hubs_qualified_key_and_the_same_local_id_on_two_machines_stays_apart(
    ) {
        // mac/agent-3 holds a role and does not run; far/agent-3 is another agent that runs.
        let team = v1::ProjectTeam {
            project_id: "p".into(),
            team_version: 2,
            members: vec![member("mac", "agent-3", 1, v1::TeamRole::Developer, 0)],
            ..Default::default()
        };
        let snap = v1::Snapshot {
            agents: vec![agent("far", "agent-3", 7, 9, true)],
            ..Default::default()
        };
        let review = |node| Ask::Role("p", (node, "agent-3"), Some(v1::TeamRole::Reviewer));
        let Some(Cmd::TeamRoleSet(mac)) = change(&snap, "p", Some(&team), &review("mac")) else {
            panic!("mac/agent-3 not named");
        };
        assert_eq!(mac.agent.unwrap().first_run_id, vec![1; 16]);
        assert!(
            mac.expected_run_id.is_empty(),
            "far's run bound to mac's agent"
        );
        let Some(Cmd::TeamRoleSet(far)) = change(&snap, "p", Some(&team), &review("far")) else {
            panic!("far/agent-3 not named");
        };
        let far_identity = far.agent.unwrap();
        assert_eq!(
            (
                far_identity.node_id.as_str(),
                far_identity.agent_id.as_str()
            ),
            ("far", "agent-3")
        );
        assert_eq!(
            (far_identity.first_run_id, far.expected_run_id),
            (vec![7; 16], vec![9; 16])
        );
        // A snapshot entry keyed by the local id alone is not the hub's key: it names nobody.
        let local = v1::Snapshot {
            agents: vec![v1::AgentSnapshot {
                agent_id: "agent-3".into(),
                ..agent("far", "agent-3", 7, 9, true)
            }],
            ..Default::default()
        };
        assert!(change(&local, "p", None, &review("far")).is_none());
    }

    #[test]
    fn show_lists_the_leader_first_and_says_how_each_holder_is_bound() {
        let team = v1::ProjectTeam {
            project_id: "p".into(),
            team_version: 7,
            members: vec![
                member("white", "agent-4", 1, v1::TeamRole::Reviewer, 2),
                member("mac", "agent-12", 3, v1::TeamRole::Developer, 0),
                member("far", "agent-3", 5, v1::TeamRole::Leader, 6),
                member("far", "agent-8", 7, v1::TeamRole::Developer, 8),
            ],
            ..Default::default()
        };
        let snap = v1::Snapshot {
            nodes: ["far", "mac"]
                .iter()
                .map(|n| v1::NodeSnapshot {
                    node_id: (*n).into(),
                    online: true,
                    ..Default::default()
                })
                .collect(),
            agents: vec![
                agent("far", "agent-3", 5, 6, true),
                agent("far", "agent-8", 7, 9, true),
            ],
            ..Default::default()
        };
        let got = rows(&snap, Some(&team));
        let got: Vec<(&str, &str, &str)> = got
            .iter()
            .map(|r| (role_word(r.role), r.agent.as_str(), r.binding))
            .collect();
        assert_eq!(
            got,
            vec![
                ("leader", "far/agent-3", "bound"),
                ("developer", "far/agent-8", "not_running"),
                ("developer", "mac/agent-12", "not_bound"),
                ("reviewer", "white/agent-4", "offline"),
            ]
        );
        assert!(rows(&snap, None).is_empty());
    }

    #[test]
    fn team_of_matches_unfolded_project_id_argument() {
        let snap = v1::Snapshot {
            team: vec![v1::ProjectTeam {
                project_id: "github.com/org/repo#1".into(),
                team_version: 3,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(team_of(&snap, "github.com/org/repo#1", "").is_some());
        assert!(team_of(&snap, "github.com/Org/Repo.git#1", "").is_some());
    }
}
