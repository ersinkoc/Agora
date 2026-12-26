//! `agora node typing ask|free|status` (ADR-0041 Amendment B, A2; t-3740): whether typing into this machine's terminal agents through
//! the hub asks for a grant each time or never. Chosen here, at the machine, by rewriting the `signed_commands` line of the node's
//! policy file (the rules are [`agora_node::typing`]); the node follows that line within seconds. Nothing is sent to the node or the
//! hub, and no window can make this change.

use std::path::Path;
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::daemon::policy_of;
use agora_node::typing::{self, Refusal, Typing};

use crate::trustcli::refuse_wrong_data_folder;
use crate::{nodepolicy, Opts, Say};

/// The policy file's text; a file that is not there is an empty policy.
pub(crate) fn read(say: &Say, file: &Path) -> Result<String, ExitCode> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(_) => {
            say.err(
                key!("cli-typing-unreadable"),
                &[("file", file.display().to_string().into())],
            );
            Err(ExitCode::from(1))
        }
    }
}

/// Says the state `text` makes of typing.
fn say_state(say: &Say, text: &str) {
    say.out(
        match typing::typing_of(&policy_of(text)) {
            Typing::Asks => key!("cli-typing-asks"),
            Typing::NeverAsks => key!("cli-typing-never-asks"),
            Typing::TeamAsks => key!("cli-typing-team-asks"),
            // `text` was read, so only a line can be unreadable here.
            Typing::UnreadAsks(_) => key!("cli-typing-unread-line"),
        },
        &[],
    );
}

/// Replaces the policy file with `text`: written beside it, flushed and renamed over it, so a full disk or an interruption leaves the
/// old file whole.
///
/// agora-ac's N3: a file that is there must be a plain file of this user's with one name; a link, a second name or another user's file is
/// left as it is.
pub(crate) fn write(say: &Say, file: &Path, text: &str) -> Result<(), ExitCode> {
    if agora_platform::check_own_file(file).is_err() {
        say.err(
            key!("cli-typing-not-own"),
            &[("file", file.display().to_string().into())],
        );
        return Err(ExitCode::from(1));
    }
    let _ = file.parent().map(std::fs::create_dir_all);
    agora_platform::write_private_durable(file, text.as_bytes()).map_err(|e| {
        say.err(
            key!("cli-typing-failed"),
            &[
                ("file", file.display().to_string().into()),
                ("reason", e.to_string().into()),
            ],
        );
        ExitCode::from(1)
    })
}

/// `agora node typing ask|free|status [--data DIR]`
pub fn typing(say: &Say, o: &Opts) -> ExitCode {
    if let Some(code) = refuse_wrong_data_folder(say, o) {
        return code;
    }
    let args: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    let file = nodepolicy::path(o);
    let _guard = match args.as_slice() {
        ["ask" | "free"] => match nodepolicy::lock(&file) {
            Ok(guard) => Some(guard),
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
        },
        _ => None,
    };
    let text = match read(say, &file) {
        Ok(text) => text,
        Err(code) => return code,
    };
    let changed = match args.as_slice() {
        ["status"] => None,
        ["ask"] => typing::ask(&text),
        ["free"] => match typing::free(&text) {
            Ok(changed) => changed,
            Err(Refusal::Unparseable) => {
                say.err(
                    key!("cli-typing-unread-refused"),
                    &[("file", file.display().to_string().into())],
                );
                return ExitCode::from(1);
            }
            Err(Refusal::TeamMode) => {
                say.err(key!("cli-typing-team-refused"), &[]);
                return ExitCode::from(1);
            }
            Err(Refusal::Covers(pattern)) => {
                say.err(
                    key!("cli-typing-covered"),
                    &[
                        ("pattern", pattern.into()),
                        ("file", file.display().to_string().into()),
                    ],
                );
                return ExitCode::from(1);
            }
        },
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    match changed {
        Some(next) => {
            if let Err(code) = write(say, &file, &next) {
                return code;
            }
            say_state(say, &next);
            say.out(key!("cli-typing-applies"), &[]);
        }
        None => say_state(say, &text),
    }
    ExitCode::SUCCESS
}
