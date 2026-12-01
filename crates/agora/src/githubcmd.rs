//! `agora node github forget ACTION` (ADR-0143): the owner checked GitHub by hand and forgets one GitHub action attempt whose outcome the
//! node could not learn, so later actions on that item are no longer refused (`unknown_previous_attempt`). Only while the node is
//! stopped: the node writes the same journal. A delivered attempt is never forgotten this way.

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
    let ["forget", action] = args.as_slice() else {
        say.err(key!("cli-bad-arguments"), &[]);
        return ExitCode::from(2);
    };
    let Some(bytes) = unhex(action).filter(|b| b.len() == 16) else {
        say.err(key!("cli-github-forget-bad-id"), &[]);
        return ExitCode::from(2);
    };
    if agora_node::control::Client::connect(&crate::socket_path(o)).is_ok() {
        say.err(key!("cli-github-forget-node-running"), &[]);
        return ExitCode::from(1);
    }
    let data = o.data.clone().unwrap_or_else(|| home().join("data"));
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

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
