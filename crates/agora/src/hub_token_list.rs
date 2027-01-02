//! `agora hub token list`: says where the scripts' token is and when it was written, never what it says.
//! The value is read only by the hub's client auth; a person who can list a hub folder must not be shown a secret.

use std::path::Path;
use std::process::ExitCode;
use std::time::UNIX_EPOCH;

use agora_i18n::key;

use crate::{hubcli, Opts, Say};

/// `agora hub token list | rotate [--hub-dir DIR]`. Rotation stays in `hubcli`; listing is kept here so it cannot read the value.
pub fn hub_token(say: &Say, o: &Opts) -> ExitCode {
    let verb = match o.positional.as_slice() {
        [] => "list",
        [v] if v == "list" || v == "rotate" => v.as_str(),
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    if !hubcli::hub_dir(o).is_dir() {
        return hubcli::not_here(say, o);
    }
    if verb == "rotate" {
        hubcli::hub_token(say, o)
    } else {
        list(say, o)
    }
}

fn list(say: &Say, o: &Opts) -> ExitCode {
    let path = hubcli::hub_dir(o).join("token");
    match written(&path) {
        Ok(made_ms) => {
            say.out(
                key!("cli-hub-token-listed"),
                &[
                    ("file", path.display().to_string().into()),
                    ("made", hubcli::utc(made_ms).into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            ExitCode::from(1)
        }
    }
}

/// When the token file was written, without opening it or following a link. The hub's own auth refuses a link here too.
fn written(path: &Path) -> Result<u64, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| path.display().to_string())?;
    if !meta.file_type().is_file() {
        return Err(path.display().to_string());
    }
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis().min(u128::from(u64::MAX)) as u64)
        .ok_or_else(|| path.display().to_string())
}
