//! `agora team reset-kept PROJECT_ID` (t-2128 S7b, c1): this machine's owner drops the numbers its node kept of a shared project's team
//! from the hub, after the hub lost versions (a hub restored from an older store, or a takeover that lost the last changes) and the
//! node refuses its statements for that (`team.grant_refused` `reason` `version`, which names both versions). It runs on this machine
//! while its local service is stopped, and goes to neither a socket nor the hub: only someone who can write this Agora home's data
//! folder can do it, as removing the file could. The rules are [`agora_node::mesh_server::reset_kept`].

use std::path::PathBuf;
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::mesh_server::{reset_kept, ResetKeptRefused};

use crate::trustcli::refuse_wrong_data_folder;
use crate::{home, Opts, Say};

fn data_dir(o: &Opts) -> PathBuf {
    o.data.clone().unwrap_or_else(|| home().join("data"))
}

pub(crate) fn reset(say: &Say, o: &Opts) -> ExitCode {
    if let Some(code) = refuse_wrong_data_folder(say, o) {
        return code;
    }
    let [project] = o.positional.as_slice() else {
        say.err(key!("cli-team-reset-kept-usage"), &[]);
        return ExitCode::from(2);
    };
    let data = data_dir(o);
    let named = [("project", project.clone().into())];
    match reset_kept(&data, project) {
        Ok(Some(kept)) => {
            say.out(
                key!("cli-team-reset-kept-done"),
                &[
                    ("project", project.clone().into()),
                    ("version", kept.team_version.to_string().into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Ok(None) => {
            say.out(key!("cli-team-reset-kept-none"), &named);
            ExitCode::SUCCESS
        }
        Err(ResetKeptRefused::Running) => {
            say.err(key!("cli-team-reset-kept-running"), &named);
            ExitCode::from(1)
        }
        Err(ResetKeptRefused::Unreadable) => {
            say.err(
                key!("cli-team-reset-kept-unreadable"),
                &[(
                    "path",
                    data.join("hub-teams.json").display().to_string().into(),
                )],
            );
            ExitCode::from(1)
        }
        Err(ResetKeptRefused::Io(_)) => {
            say.err(
                key!("cli-team-reset-kept-failed"),
                &[("dir", data.display().to_string().into())],
            );
            ExitCode::from(1)
        }
    }
}
