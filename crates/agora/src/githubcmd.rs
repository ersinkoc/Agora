//! `agora node github forget ACTION` (ADR-0143): the owner checked GitHub by hand and forgets one GitHub action attempt whose outcome the
//! node could not learn, so later actions on that item are no longer refused (`unknown_previous_attempt`). Only while the node is
//! stopped: the node writes the same journal. A delivered attempt is never forgotten this way.
//!
//! `agora node github connect` and `disconnect` (ADR-0172 decisions 3 and 4): the machine's own owner binds the project of the folder
//! it runs in (or `--project`/`--cwd`) read-only to the repository its `origin` names, through this machine's `gh` login, or removes
//! that binding. They go to the running node over its local socket, which checks its policy, the folder and GitHub as for a signed
//! connect from the window; an App binding is never touched.

use std::process::ExitCode;

use agora_i18n::key;

use crate::{home, Opts, Say};

pub fn github(say: &Say, o: &Opts) -> ExitCode {
    let args: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    if args == ["post-commit"] {
        let data = o.data.clone().unwrap_or_else(|| home().join("data"));
        return match agora_node::signal_local_post_commit(&data) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => {
                say.err(key!("cli-github-post-commit-disabled"), &[]);
                ExitCode::from(1)
            }
            Err(_) => {
                say.err(key!("cli-github-post-commit-failed"), &[]);
                ExitCode::from(1)
            }
        };
    }
    match args.as_slice() {
        ["connect"] => return gh_connect(say, o),
        ["disconnect"] => return gh_disconnect(say, o),
        _ => {}
    }
    let ["forget", action] = args.as_slice() else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let Some(bytes) = unhex(action).filter(|b| b.len() == 16) else {
        say.err(key!("cli-github-forget-bad-id"), &[]);
        return ExitCode::from(2);
    };
    let data = o.data.clone().unwrap_or_else(|| home().join("data"));
    // F518977: the lock too. A node that runs and takes no connection must not have its file changed under it.
    if crate::node_holds_data(&data) || crate::frontdoor::node_is_there(&crate::socket_path(o)) {
        say.err(key!("cli-github-forget-node-running"), &[]);
        return ExitCode::from(1);
    }
    match agora_node::forget_github_attempt(&data, &bytes) {
        Ok(true) => {
            say.out(key!("cli-github-forgot"), &[("action", (*action).into())]);
            ExitCode::SUCCESS
        }
        Ok(false) => {
            say.err(
                key!("cli-github-forget-none"),
                &[("action", (*action).into())],
            );
            ExitCode::from(1)
        }
        Err(_) => {
            say.err(key!("cli-github-forget-failed"), &[]);
            ExitCode::from(1)
        }
    }
}

/// The project of the folder the command names (`--project`, `--cwd`, else the current folder), on the running node.
fn project_here(say: &Say, o: &Opts) -> Result<(agora_node::control::Client, String), ExitCode> {
    let mut c = crate::connect(say, o)?;
    let info = crate::inspect_directory(say, &mut c, &crate::selected_path(o), false)?;
    if info.project_id.is_empty() {
        say.err(
            key!("cli-github-not-a-project"),
            &[("path", info.path.into())],
        );
        return Err(ExitCode::from(1));
    }
    Ok((c, info.project_id))
}

fn gh_connect(say: &Say, o: &Opts) -> ExitCode {
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
    let (mut c, project_id) = match project_here(say, o) {
        Ok(found) => found,
        Err(code) => return code,
    };
    let plan = match crate::call(
        say,
        &mut c,
        Cmd::ProjectGithubConnectPlan(v1::ProjectGitHubConnectPlan {
            project_id: project_id.clone(),
        }),
    ) {
        Ok(v1::CommandOk {
            result: Some(Ok_::ProjectGithubConnectPlan(plan)),
        }) => plan,
        Ok(_) => return ExitCode::from(1),
        Err(code) => return code,
    };
    match crate::call(
        say,
        &mut c,
        Cmd::ProjectGithubConnect(v1::ProjectGitHubConnect {
            project_id,
            repository: plan.repository,
            authorization: None,
        }),
    ) {
        Ok(v1::CommandOk {
            result: Some(Ok_::ProjectGithubConnected(done)),
        }) => {
            let key = if done.private {
                key!("cli-github-connected-private")
            } else {
                key!("cli-github-connected")
            };
            say.out(key, &[("repository", done.repository.into())]);
            ExitCode::SUCCESS
        }
        Ok(_) => ExitCode::from(1),
        Err(code) => code,
    }
}

fn gh_disconnect(say: &Say, o: &Opts) -> ExitCode {
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    let (mut c, project_id) = match project_here(say, o) {
        Ok(found) => found,
        Err(code) => return code,
    };
    match crate::call(
        say,
        &mut c,
        Cmd::ProjectGithubDisconnect(v1::ProjectGitHubDisconnect { project_id }),
    ) {
        Ok(_) => {
            say.out(key!("cli-github-disconnected"), &[]);
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
