//! `agora team grant PROJECT_ID [--hours N] [--actions create,give,take_back_stale] [--include-skip-permissions]` and
//! `agora team grant PROJECT_ID end` (ADR-0155 slice 2, t-2128 S5b): the owner's grant to the project's leader, the only thing that lets a
//! leader give tasks (`task_give`), or its end.
//!
//! It runs on the hub's machine, as its owner, like the rest of `agora team`: one hub session reads the first snapshot (the project's team,
//! its version and its leader's bound run) and sends the change. The grant is signed with this machine's terminal key (`tui-device.p8`),
//! which must be one of the owner's own devices that the leader's machine trusts: that machine checks it, never the hub. It names the
//! leader's bound run, so a leader that restarts needs a new grant. The hub passes it to the machine that writes the project's team.
//! An end is the owner's command alone (it only narrows).

use std::process::ExitCode;
use std::time::Duration;

use agora_i18n::{key, Arg};
use agora_protocol::team_grant::{actions_ok, message_of, DEFAULT_ACTIONS, MAX_GRANT_MS};
use agora_protocol::v1::{self, command_ok, command_request::Command as Cmd};

use crate::{home, Opts, Say};

/// How long the hub and the writer may take to answer.
const WAIT: Duration = Duration::from_secs(15);
const HOUR_MS: u64 = 60 * 60 * 1000;

/// What a command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    Grant {
        project: String,
        hours: u64,
        actions: Vec<String>,
        include_skip_permissions: bool,
    },
    End {
        project: String,
    },
}

/// Why a command line was not understood: a Fluent key and its arguments.
type Said = (&'static str, Vec<(&'static str, Arg)>);

/// Reads `agora team grant ...` (the words after `grant`, and its flags).
pub(crate) fn parse(o: &Opts) -> Result<Ask, Said> {
    let bad = || (key!("cli-bad-arguments"), Vec::new());
    let words: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    match words.as_slice() {
        [project, "end"] => {
            if o.hours.is_some() || o.actions.is_some() || o.include_skip_permissions {
                return Err(bad());
            }
            Ok(Ask::End {
                project: (*project).to_string(),
            })
        }
        [project] => {
            let hours = o.hours.unwrap_or(DEFAULT_HOURS);
            if hours == 0 || hours.saturating_mul(HOUR_MS) > MAX_GRANT_MS {
                return Err((key!("cli-team-grant-bad-hours"), Vec::new()));
            }
            let mut actions: Vec<String> = match &o.actions {
                Some(list) => list
                    .split(',')
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect(),
                None => DEFAULT_ACTIONS.iter().map(|a| (*a).to_string()).collect(),
            };
            actions.sort();
            actions.dedup();
            if !actions_ok(&actions) {
                return Err((
                    key!("cli-team-grant-bad-actions"),
                    vec![("actions", Arg::Str(o.actions.clone().unwrap_or_default()))],
                ));
            }
            Ok(Ask::Grant {
                project: (*project).to_string(),
                hours,
                actions,
                include_skip_permissions: o.include_skip_permissions,
            })
        }
        _ => Err(bad()),
    }
}

/// The grant lasts this many hours unless the owner says otherwise (ADR-0155: 4 by default, 24 at most).
const DEFAULT_HOURS: u64 = 4;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// 32 lowercase hex characters from the system's random source.
fn fresh_nonce() -> Option<String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// The command to send for `ask` against the hub's `team`, signed by `device` at `now` with `nonce`; `None` when the project has no
/// leader bound to a running agent (a grant names that run).
pub(crate) fn command(
    ask: &Ask,
    team: Option<&v1::ProjectTeam>,
    device: Option<&agora_tui::device::Device>,
    now: u64,
    nonce: &str,
) -> Option<Cmd> {
    let team = team?;
    match ask {
        Ask::End { .. } => Some(Cmd::TeamGrantSet(v1::TeamGrantSet {
            project_id: team.project_id.clone(),
            expected_team_version: team.team_version,
            change: Some(v1::team_grant_set::Change::End(true)),
        })),
        Ask::Grant {
            hours,
            actions,
            include_skip_permissions,
            ..
        } => {
            let leader = team.members.iter().find(|m| {
                m.role() == v1::TeamRole::Leader && m.bound_run_id.len() == 16 && m.agent.is_some()
            })?;
            let device = device?;
            let mut g = v1::TeamGrant {
                project_id: agora_core::fold_project_id(&team.project_id).into_owned(),
                leader: leader.agent.clone(),
                bound_run_id: leader.bound_run_id.clone(),
                team_version: team.team_version.checked_add(1)?,
                actions: actions.clone(),
                include_skip_permissions: *include_skip_permissions,
                issued_at_ms: now,
                expires_at_ms: now.saturating_add(hours.saturating_mul(HOUR_MS)),
                nonce: nonce.to_string(),
                signer_device_id: device.id.clone(),
                signature: Vec::new(),
            };
            g.signature = device.sign(&message_of(&g))?;
            Some(Cmd::TeamGrantSet(v1::TeamGrantSet {
                project_id: team.project_id.clone(),
                expected_team_version: team.team_version,
                change: Some(v1::team_grant_set::Change::Grant(g)),
            }))
        }
    }
}

pub(crate) fn grant(say: &Say, o: &Opts) -> ExitCode {
    let ask = match parse(o) {
        Ok(a) => a,
        Err((id, args)) => {
            say.err(id, &args);
            if id == key!("cli-bad-arguments") {
                say.usage_error();
            }
            return ExitCode::from(2);
        }
    };
    // This machine's terminal key, never made here: it must already be one of the owner's devices. An end signs nothing.
    let device = match ask {
        Ask::End { .. } => None,
        Ask::Grant { .. } => match agora_platform::read_small_regular_file_no_follow(
            &home().join("tui-device.p8"),
            64 * 1024,
        )
        .ok()
        .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
        {
            Some(d) => Some(d),
            None => {
                say.err(key!("cli-team-grant-no-key"), &[]);
                return ExitCode::from(1);
            }
        },
    };
    let mut session = match crate::teamcmd::connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let Some(snapshot) = crate::teamcmd::first_snapshot(&mut session) else {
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
        Ask::Grant { project, .. } | Ask::End { project } => project.clone(),
    };
    let folded = agora_core::fold_project_id(&project);
    let team = snapshot
        .team
        .iter()
        .find(|t| agora_core::fold_project_id(&t.project_id) == folded);
    let Some(nonce) = fresh_nonce() else {
        say.err(
            key!("cli-hub-failed"),
            &[("reason", say.text(key!("cli-reason-no-random"), &[]).into())],
        );
        return ExitCode::from(1);
    };
    let Some(cmd) = command(&ask, team, device.as_ref(), now_ms(), &nonce) else {
        say.err(
            key!("cli-team-grant-no-leader"),
            &[("project", project.as_str().into())],
        );
        return ExitCode::from(1);
    };
    match session.command_info("", cmd, WAIT) {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::Team(after)),
        }) => {
            let version = Arg::Num(i64::try_from(after.team_version).unwrap_or(i64::MAX));
            match &ask {
                Ask::Grant {
                    hours,
                    include_skip_permissions,
                    ..
                } => {
                    // The leader as the writer answered (agora-ac's nit: not the snapshot read before the send).
                    let leader = after
                        .members
                        .iter()
                        .find(|m| m.role() == v1::TeamRole::Leader)
                        .and_then(|m| m.agent.as_ref())
                        .map(|a| format!("{}/{}", a.node_id, a.agent_id))
                        .unwrap_or_default();
                    say.out(
                        key!("cli-team-grant-done"),
                        &[
                            ("agent", leader.into()),
                            ("project", project.as_str().into()),
                            ("hours", Arg::Num(i64::try_from(*hours).unwrap_or(24))),
                            ("version", version),
                        ],
                    );
                    // It widens to agents that act without asking: said, as the window's confirmation says it.
                    if *include_skip_permissions {
                        say.out(key!("cli-team-grant-skip-disclosure"), &[]);
                    }
                }
                Ask::End { .. } => say.out(
                    key!("cli-team-grant-ended"),
                    &[("project", project.as_str().into()), ("version", version)],
                ),
            }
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
            match crate::teamcmd::refusal(&e) {
                Some(id) => say.err(
                    key!("cli-error"),
                    &[
                        ("code", e.code.as_str().into()),
                        (
                            "message",
                            say.text(
                                id,
                                &[
                                    ("agent", Arg::Str(String::new())),
                                    ("project", Arg::Str(project.clone())),
                                ],
                            )
                            .into(),
                        ),
                    ],
                ),
                None => say.remote_error(&e),
            }
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn opts(words: &[&str]) -> Opts {
        Opts {
            positional: words.iter().map(|w| (*w).to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_grant_command_line_is_read_and_a_wrong_one_refused() {
        assert_eq!(
            parse(&opts(&["p"])),
            Ok(Ask::Grant {
                project: "p".into(),
                hours: 4,
                actions: vec!["create".into(), "give".into()],
                include_skip_permissions: false
            })
        );
        let mut o = opts(&["p"]);
        o.hours = Some(24);
        o.actions = Some("give,give,take_back_stale".into());
        o.include_skip_permissions = true;
        assert_eq!(
            parse(&o),
            Ok(Ask::Grant {
                project: "p".into(),
                hours: 24,
                actions: vec!["give".into(), "take_back_stale".into()],
                include_skip_permissions: true
            })
        );
        assert_eq!(
            parse(&opts(&["p", "end"])),
            Ok(Ask::End {
                project: "p".into()
            })
        );
        for hours in [0, 25] {
            let mut o = opts(&["p"]);
            o.hours = Some(hours);
            assert_eq!(parse(&o).unwrap_err().0, key!("cli-team-grant-bad-hours"));
        }
        let mut o = opts(&["p"]);
        o.actions = Some("give,approve".into());
        assert_eq!(parse(&o).unwrap_err().0, key!("cli-team-grant-bad-actions"));
        let mut o = opts(&["p", "end"]);
        o.hours = Some(2);
        assert_eq!(parse(&o).unwrap_err().0, key!("cli-bad-arguments"));
        for words in [&[][..], &["p", "q"], &["p", "end", "x"]] {
            assert_eq!(
                parse(&opts(words)).unwrap_err().0,
                key!("cli-bad-arguments"),
                "{words:?}"
            );
        }
    }

    /// The grant names the team's bound leader and the next version, carries the folded project id and the signature of the terminal
    /// key over the shared bytes; a team without a bound leader gets none; an end signs nothing.
    #[test]
    fn the_grant_names_the_bound_leader_at_the_next_version_signed_by_the_terminal_key() {
        let (device, _) = agora_tui::device::Device::generate().unwrap();
        let leader = v1::TeamAgentIdentity {
            node_id: "desk".into(),
            agent_id: "agent-1".into(),
            first_run_id: vec![1; 16],
        };
        let team = |bound: Vec<u8>| v1::ProjectTeam {
            grant: None,
            refused_by: Vec::new(),
            project_id: "github.com/Acme/Shop".into(),
            local_board_node_id: "desk".into(),
            team_version: 5,
            members: vec![v1::TeamMember {
                agent: Some(leader.clone()),
                role: v1::TeamRole::Leader as i32,
                bound_run_id: bound,
            }],
        };
        let ask = parse(&opts(&["github.com/acme/shop"])).unwrap();
        let nonce = "00112233445566778899aabbccddeeff";
        let Some(Cmd::TeamGrantSet(set)) = command(
            &ask,
            Some(&team(vec![0xa1; 16])),
            Some(&device),
            1_000,
            nonce,
        ) else {
            panic!("no command");
        };
        assert_eq!(set.expected_team_version, 5);
        let Some(v1::team_grant_set::Change::Grant(g)) = set.change else {
            panic!("not a grant");
        };
        assert_eq!(
            (
                g.project_id.as_str(),
                g.team_version,
                g.leader.as_ref(),
                g.bound_run_id.as_slice()
            ),
            (
                &*agora_core::fold_project_id("github.com/Acme/Shop"),
                6,
                Some(&leader),
                [0xa1u8; 16].as_slice()
            )
        );
        assert_eq!(g.expires_at_ms - g.issued_at_ms, 4 * HOUR_MS);
        let key = ring::signature::UnparsedPublicKey::new(
            &ring::signature::ECDSA_P256_SHA256_FIXED,
            device.public_key(),
        );
        assert!(key.verify(&message_of(&g), &g.signature).is_ok());
        // No leader bound to a running agent: nothing to give the grant to.
        assert!(command(&ask, Some(&team(Vec::new())), Some(&device), 1_000, nonce).is_none());
        assert!(command(&ask, None, Some(&device), 1_000, nonce).is_none());
        // An end signs nothing and names the version read.
        let end = parse(&opts(&["p", "end"])).unwrap();
        assert!(matches!(
            command(&end, Some(&team(Vec::new())), None, 1_000, nonce),
            Some(Cmd::TeamGrantSet(v1::TeamGrantSet {
                expected_team_version: 5,
                change: Some(v1::team_grant_set::Change::End(true)),
                ..
            }))
        ));
    }
}
