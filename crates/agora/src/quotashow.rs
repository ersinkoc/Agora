//! `agora quota show` and `agora task advice` (ADR-0156 slice 2, t-2155): what the hub answers about plan limits, from the hub's machine
//! as its owner (the hub folder's token, like `agora quota project`).
//! - `agora quota show --project PROJECT`: decision 7's three lists for one project: each route's state with the reading it came from,
//!   the machines that do not share, the routes allowed and where a kind could start on them, and the project's running agents.
//! - `agora quota show`: the owner's group words as the machines took them (machine, kind, account, group).
//! - `agora task advice TASK_ID --project PROJECT [--board MACHINE] [--kind KIND] [--role ROLE]`: where the task could go, ranked, listed
//!   apart and excluded, with the holder and its leased paths. `--board` names the machine whose own board holds it (the shared board
//!   otherwise). Read only: nothing is moved, started or granted.

use std::process::ExitCode;

use agora_i18n::{key, Arg};
use agora_protocol::v1::{self, command_ok, command_request::Command as Cmd};

use crate::quotacmd::{connect, WAIT};
use crate::{Opts, Say};

/// Minutes from `from` to `to` (0 when `to` is not after it).
fn minutes(from: u64, to: u64) -> i64 {
    i64::try_from(to.saturating_sub(from) / 60_000).unwrap_or(i64::MAX)
}

/// One route's state, said in one line.
fn route_line(say: &Say, r: &v1::QuotaRouteState, now_ms: u64) {
    let args: Vec<(&str, Arg)> = vec![
        ("route", r.route.as_str().into()),
        ("kind", r.kind.as_str().into()),
        ("level", r.level.as_str().into()),
        ("reason", r.reason.as_str().into()),
        ("machine", r.node_id.as_str().into()),
        ("window", r.window.as_str().into()),
        ("age", minutes(r.observed_at_ms, now_ms).into()),
        ("resets", minutes(now_ms, r.resets_at_ms).into()),
        ("attribution", r.attribution.as_str().into()),
    ];
    let k = match (r.state.as_str(), r.reason.as_str()) {
        ("fresh", _) if r.ready => key!("cli-quota-route-ready"),
        ("fresh", _) => key!("cli-quota-route-fresh-not-ready"),
        ("exhausted", _) => key!("cli-quota-route-exhausted"),
        ("reset", _) => key!("cli-quota-route-reset"),
        (_, "never_observed") if r.kind.is_empty() => {
            key!("cli-quota-route-never-observed-no-kind")
        }
        (_, "never_observed") => key!("cli-quota-route-never-observed"),
        _ => key!("cli-quota-route-unknown"),
    };
    say.out(k, &args);
}

/// `agora quota show [--project PROJECT]`.
pub(crate) fn show(say: &Say, o: &Opts) -> ExitCode {
    if !o.positional.is_empty() {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    let mut session = match connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    if !session.supports(agora_protocol::handshake::QUOTA_VIEW_V1) {
        say.err(key!("cli-quota-view-not-supported"), &[]);
        return ExitCode::from(1);
    }
    let Some(project) = &o.project else {
        return match session.command_info("", Cmd::QuotaGroupsGet(v1::QuotaGroupsGet {}), WAIT) {
            Ok(v1::CommandOk {
                result: Some(command_ok::Result::QuotaGroups(g)),
            }) => {
                if g.words.is_empty() {
                    say.out(key!("cli-quota-groups-none"), &[]);
                }
                for w in &g.words {
                    let args: Vec<(&str, Arg)> = vec![
                        ("machine", w.node_id.as_str().into()),
                        ("kind", w.kind.as_str().into()),
                        ("account", w.account.as_str().into()),
                        ("group", w.group.as_str().into()),
                    ];
                    let k = match (w.account.is_empty(), w.group.is_empty()) {
                        (true, false) => key!("cli-quota-groups-default"),
                        (false, false) => key!("cli-quota-groups-account"),
                        (true, true) => key!("cli-quota-groups-default-cleared"),
                        (false, true) => key!("cli-quota-groups-account-cleared"),
                    };
                    say.out(k, &args);
                }
                ExitCode::SUCCESS
            }
            Ok(_) => unexpected(say),
            Err(e) => {
                say.remote_error(&e);
                ExitCode::from(1)
            }
        };
    };
    let get = Cmd::ProjectQuotaViewGet(v1::ProjectQuotaViewGet {
        project_id: project.clone(),
    });
    let view = match session.command_info("", get, WAIT) {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::ProjectQuotaView(v)),
        }) => v,
        Ok(_) => return unexpected(say),
        Err(e) => {
            say.remote_error(&e);
            return ExitCode::from(1);
        }
    };
    let project: Arg = view.project_id.as_str().into();
    if !view.share {
        say.out(key!("cli-quota-show-off"), &[("project", project)]);
        return ExitCode::SUCCESS;
    }
    say.out(key!("cli-quota-show-title"), &[("project", project)]);
    if view.routes.is_empty() {
        say.out(key!("cli-quota-show-no-routes"), &[]);
    }
    for r in &view.routes {
        route_line(say, r, view.now_ms);
    }
    if !view.not_shared.is_empty() {
        say.out(
            key!("cli-quota-show-not-shared"),
            &[("machines", view.not_shared.join(", ").into())],
        );
    }
    for a in &view.allowed {
        say.out(
            if a.would_start_on.is_empty() {
                key!("cli-quota-show-allowed-nowhere")
            } else {
                key!("cli-quota-show-allowed")
            },
            &[
                ("route", a.route.as_str().into()),
                ("kind", a.kind.as_str().into()),
                ("machines", a.would_start_on.join(", ").into()),
            ],
        );
    }
    for a in &view.agents {
        say.out(
            if a.route.is_empty() {
                key!("cli-quota-show-agent-no-route")
            } else {
                key!("cli-quota-show-agent")
            },
            &[
                ("agent", a.agent_id.as_str().into()),
                ("kind", a.kind.as_str().into()),
                ("route", a.route.as_str().into()),
                ("give", a.give.as_str().into()),
            ],
        );
    }
    ExitCode::SUCCESS
}

/// The team role a word names (`TeamRole` as a number), or `None`.
fn role(word: &str) -> Option<i32> {
    use v1::TeamRole;
    Some(match agora_core::team::Role::parse(word)? {
        agora_core::team::Role::Leader => TeamRole::Leader,
        agora_core::team::Role::Developer => TeamRole::Developer,
        agora_core::team::Role::Reviewer => TeamRole::Reviewer,
        agora_core::team::Role::Communications => TeamRole::Communications,
        agora_core::team::Role::BoardKeeper => TeamRole::BoardKeeper,
    } as i32)
}

/// `agora task advice TASK_ID --project PROJECT [--board MACHINE] [--kind KIND] [--role ROLE]`.
pub(crate) fn advice(say: &Say, o: &Opts) -> ExitCode {
    let ([task], Some(project)) = (o.positional.as_slice(), &o.project) else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let wanted_role = match o.role.as_deref() {
        None => 0,
        Some(word) => match role(word) {
            Some(r) => r,
            None => {
                say.bad_arguments();
                return ExitCode::from(2);
            }
        },
    };
    let mut session = match connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    if !session.supports(agora_protocol::handshake::QUOTA_VIEW_V1) {
        say.err(key!("cli-quota-view-not-supported"), &[]);
        return ExitCode::from(1);
    }
    let get = Cmd::TaskRouteAdviceGet(v1::TaskRouteAdviceGet {
        project_id: project.clone(),
        board_node_id: o.board.clone().unwrap_or_default(),
        task_id: task.clone(),
        kind: o.kind.clone().unwrap_or_default(),
        role: wanted_role,
    });
    let a = match session.command_info("", get, WAIT) {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::TaskRouteAdvice(a)),
        }) => a,
        Ok(_) => return unexpected(say),
        Err(e) => {
            say.remote_error(&e);
            return ExitCode::from(1);
        }
    };
    if !a.share {
        say.out(
            key!("cli-quota-show-off"),
            &[("project", a.project_id.as_str().into())],
        );
        return ExitCode::SUCCESS;
    }
    say.out(
        key!("cli-advice-title"),
        &[("task", a.task_id.as_str().into())],
    );
    if !a.holder_agent_id.is_empty() {
        say.out(
            key!("cli-advice-holder"),
            &[("agent", a.holder_agent_id.as_str().into())],
        );
        if let Some(plan) = &a.holder_plan {
            route_line(say, plan, a.now_ms);
        }
        for l in &a.holder_leases {
            say.out(
                key!("cli-advice-lease"),
                &[
                    ("path", l.path.as_str().into()),
                    ("left", minutes(a.now_ms, l.expires_at_ms).into()),
                ],
            );
        }
    }
    let section = |title, list: &[v1::RouteCandidate]| {
        if list.is_empty() {
            return;
        }
        say.out(title, &[]);
        for c in list {
            let who: Arg = if c.agent_id.is_empty() {
                c.node_id.as_str().into()
            } else {
                c.agent_id.as_str().into()
            };
            say.out(
                if c.agent_id.is_empty() {
                    key!("cli-advice-start")
                } else {
                    key!("cli-advice-agent")
                },
                &[
                    ("who", who),
                    ("kind", c.kind.as_str().into()),
                    ("route", c.route.as_str().into()),
                    ("place", c.place.as_str().into()),
                ],
            );
            if !c.reason.is_empty() {
                say.out(
                    key!("cli-advice-why"),
                    &[("reason", c.reason.as_str().into())],
                );
            }
        }
    };
    section(key!("cli-advice-ranked"), &a.ranked);
    section(key!("cli-advice-listed"), &a.listed);
    section(key!("cli-advice-excluded"), &a.excluded);
    if a.ranked.is_empty() {
        say.out(key!("cli-advice-none-ready"), &[]);
    }
    ExitCode::SUCCESS
}

fn unexpected(say: &Say) -> ExitCode {
    say.err(
        key!("cli-hub-failed"),
        &[(
            "reason",
            say.text(key!("cli-reason-unexpected-answer"), &[]).into(),
        )],
    );
    ExitCode::from(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_words_and_minutes() {
        assert_eq!(role("leader"), Some(v1::TeamRole::Leader as i32));
        assert_eq!(role("board_keeper"), Some(v1::TeamRole::BoardKeeper as i32));
        assert_eq!(role("boss"), None);
        assert_eq!(minutes(0, 125_000), 2);
        assert_eq!(minutes(10, 5), 0);
    }
}
