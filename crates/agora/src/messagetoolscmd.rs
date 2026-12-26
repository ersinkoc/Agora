//! `agora node message-tools ask|allow|status` (ADR-0213): whether Claude Code agents on this machine ask before they read and send
//! messages through the mesh server. Chosen here, at the machine, by one line of the node's policy file (the rules are
//! [`agora_node::unasked`]); the hub and a window cannot set it. `allow` is a person's own yes in a terminal: an agent that runs it is
//! refused, and there is no `--yes`.

use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::daemon::policy_of;
use agora_node::unasked;

use crate::trustcli::refuse_wrong_data_folder;
use crate::{nodepolicy, typingcmd, Opts, Say};

/// The built-in kinds whose settings can hold such rules. A kind of the person's own manifests folder is not counted here; it gets the
/// rules all the same.
const KINDS: [&str; 1] = ["claude-code"];

fn say_state(say: &Say, text: &str, data: &std::path::Path) {
    let policy = policy_of(text);
    say.out(
        if policy.unasked_tools {
            key!("cli-message-tools-allowed")
        } else {
            key!("cli-message-tools-ask")
        },
        &[],
    );
    if policy.unasked_tools {
        say.out(key!("cli-message-tools-risk"), &[]);
        // The rules lie in the settings file a run gets anyway; without it there are none.
        if !policy.self_report {
            say.out(key!("cli-message-tools-no-file"), &[]);
        }
    }
    let running = unasked::running_of(data, &KINDS);
    if running > 0 {
        say.out(
            key!("cli-message-tools-running"),
            &[("count", i64::try_from(running).unwrap_or(i64::MAX).into())],
        );
    }
}

/// The person's yes, in a terminal. `None`: there is no terminal.
fn confirmed(say: &Say) -> Option<bool> {
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return None;
    }
    let mut err = std::io::stderr();
    let _ = write!(err, "{} ", say.text(key!("cli-message-tools-confirm"), &[]));
    let _ = err.flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).ok()?;
    Some(matches!(
        line.trim().to_lowercase().as_str(),
        "y" | "yes" | "e" | "evet"
    ))
}

/// `agora node message-tools ask|allow|status [--data DIR]`
pub fn message_tools(say: &Say, o: &Opts) -> ExitCode {
    if let Some(code) = refuse_wrong_data_folder(say, o) {
        return code;
    }
    let args: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    let allow = match args.as_slice() {
        ["status"] => None,
        ["ask"] => Some(false),
        ["allow"] => Some(true),
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    let file = nodepolicy::path(o);
    let data = file.parent().unwrap_or(&file).to_path_buf();
    if allow == Some(true) {
        if unasked::started_by_agent(&data) {
            say.err(key!("cli-message-tools-from-agent"), &[]);
            return ExitCode::from(1);
        }
        // On the same output as the question: nobody is asked without having been shown the risk.
        say.err(key!("cli-message-tools-risk"), &[]);
        match confirmed(say) {
            Some(true) => {}
            Some(false) => {
                say.out(key!("cli-message-tools-unchanged"), &[]);
                return ExitCode::from(1);
            }
            None => {
                say.err(key!("cli-message-tools-no-terminal"), &[]);
                return ExitCode::from(1);
            }
        }
    }
    // Taken after the question, which may stand for minutes.
    let _guard = match allow.map(|_| nodepolicy::lock(&file)).transpose() {
        Ok(guard) => guard,
        Err(error) => {
            say.err(
                key!("cli-typing-failed"),
                &[
                    ("file", file.display().to_string().into()),
                    ("reason", error.to_string().into()),
                ],
            );
            return ExitCode::FAILURE;
        }
    };
    let text = match typingcmd::read(say, &file) {
        Ok(text) => text,
        Err(code) => return code,
    };
    match allow.and_then(|allow| unasked::set(&text, allow)) {
        Some(next) => {
            if let Err(code) = typingcmd::write(say, &file, &next) {
                return code;
            }
            say_state(say, &next, &data);
        }
        None => say_state(say, &text, &data),
    }
    ExitCode::SUCCESS
}
