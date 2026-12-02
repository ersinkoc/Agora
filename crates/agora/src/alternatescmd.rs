use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::doctor::{Check, Status};
use agora_node::git::trusted_alternates as registry;

use crate::workspacescmd::{node_agents, shown};
use crate::{home, socket_path, Opts, Say};

fn data_dir(o: &Opts) -> PathBuf {
    o.data.clone().unwrap_or_else(|| home().join("data"))
}

pub(crate) fn trust(say: &Say, o: &Opts) -> ExitCode {
    let [path] = o.positional.as_slice() else {
        say.err(key!("cli-bad-arguments"), &[]);
        return ExitCode::from(2);
    };
    let checkout = Path::new(path);
    let data = data_dir(o);
    if o.untrust {
        if registry::revoke(&data, checkout).is_err() {
            say.err(key!("cli-alternates-write-failed"), &[]);
            return ExitCode::from(1);
        }
        say.out(key!("cli-alternates-untrusted"), &[]);
        return ExitCode::SUCCESS;
    }

    let Ok(baseline) = registry::Baseline::capture(checkout) else {
        say.err(key!("cli-alternates-invalid"), &[]);
        return ExitCode::from(1);
    };
    let Ok(Some(list)) = node_agents(&socket_path(o)) else {
        say.err(key!("cli-alternates-node-required"), &[]);
        return ExitCode::from(1);
    };
    // Persisted records bind managed worktrees even when an on-disk .git link moves.
    let worktree_root = o
        .worktrees
        .clone()
        .unwrap_or_else(|| home().join("worktrees"));
    let records = agora_node::workspaces::Workspaces::at(&data, &worktree_root).records();
    let agent_overlaps = |folder: &str| {
        let path = Path::new(folder);
        let canonical = agora_platform::canonicalize_plain(path).ok();
        baseline.overlaps_agent(path)
            || records.iter().any(|r| {
                canonical
                    .as_deref()
                    .unwrap_or(path)
                    .starts_with(&r.links.work)
                    && baseline.overlaps_agent(&r.checkout)
            })
    };
    if list.agents.iter().any(|a| agent_overlaps(&a.worktree_id))
        || list.interrupted.iter().any(|a| agent_overlaps(&a.folder))
    {
        say.err(key!("cli-alternates-agent-in-use"), &[]);
        return ExitCode::from(1);
    }
    if baseline.save(&data).is_err() {
        say.err(key!("cli-alternates-write-failed"), &[]);
        return ExitCode::from(1);
    }
    say.out(
        key!("cli-alternates-trusted"),
        &[(
            "path",
            shown(&baseline.checkout().display().to_string()).into(),
        )],
    );
    ExitCode::SUCCESS
}

pub(crate) fn doctor(o: &Opts) -> Vec<Check> {
    match registry::checkouts(&data_dir(o)) {
        Ok(paths) => paths
            .into_iter()
            .map(|path| Check {
                id: "trusted-alternates",
                status: Status::Ok,
                detail: shown(&path.display().to_string()),
                args: Vec::new(),
            })
            .collect(),
        Err(_) => vec![Check {
            id: "trusted-alternates",
            status: Status::Warn,
            detail: String::new(),
            args: Vec::new(),
        }],
    }
}
