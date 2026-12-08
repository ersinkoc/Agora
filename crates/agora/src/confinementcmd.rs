//! `agora confinement enable-namespaces [PROGRAM]` and `agora confinement disable-namespaces` (ADR-0151 decision 4, Linux): the
//! one-time root step on Ubuntu 24.04 and later, which restricts unprivileged user namespaces to programs an AppArmor profile allows.
//! `enable-namespaces` writes one profile, `/etc/apparmor.d/agora`, for this program (or PROGRAM, a build of it elsewhere), with the
//! `userns` rule and nothing else, and loads it; `disable-namespaces` unloads and removes it. Only for a root-owned install: a program
//! its user can replace would hand user namespaces to anything put at that path. Both run only as root (the person runs
//! them with `sudo`); Agora never runs `sudo` and never asks for a password. The node gives confined agents their own namespaces
//! from its next start.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agora_i18n::key;
use agora_platform::PrepareRefusal;

use crate::Say;

/// The profile's name and file: the binary's own name, the one place the product name comes from here.
const NAME: &str = env!("CARGO_BIN_NAME");

/// `agora confinement <op> [PROGRAM]`.
pub(crate) fn confinement(say: &Say, op: &str, program: Option<&str>) -> ExitCode {
    let result = match op {
        "enable-namespaces" => enable(say, program),
        _ => disable(say),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(refusal) => {
            say.err(
                key!("cli-confinement-refused"),
                &[("reason", refusal.token().into())],
            );
            ExitCode::from(1)
        }
    }
}

fn enable(say: &Say, program: Option<&str>) -> Result<(), agora_platform::ProfileRefusal> {
    let program = match program {
        Some(p) => {
            std::fs::canonicalize(p).map_err(|_| agora_platform::ProfileRefusal::BadProgram)?
        }
        None => {
            agora_platform::own_program().map_err(|_| agora_platform::ProfileRefusal::BadProgram)?
        }
    };
    let file = agora_platform::enable_agent_namespaces(NAME, &program)?;
    say.out(
        key!("cli-confinement-enabled"),
        &[
            ("file", file.display().to_string().into()),
            ("program", program.display().to_string().into()),
        ],
    );
    Ok(())
}

fn disable(say: &Say) -> Result<(), agora_platform::ProfileRefusal> {
    if agora_platform::disable_agent_namespaces(NAME)? {
        say.out(key!("cli-confinement-disabled"), &[]);
    } else {
        say.out(key!("cli-confinement-none"), &[]);
    }
    Ok(())
}

/// `agora doctor`: the profile `enable-namespaces` wrote names a program others than root can now write
/// (`confined-namespaces-profile-writable`: whoever can write it can put any program there and get user namespaces; detail: that
/// program), or another program than this one (an update moved it), so confined agents lost their namespaces until the step is run
/// again (`confined-namespaces-profile-moved`; detail: the program the profile names, `$program`: this one). t-4575: or it names this
/// program, but the running node still runs the file an update replaced since it started, which the profile may no longer cover, so
/// its confined starts may fail until it restarts (`confined-namespaces-node-replaced`; detail: the node's process).
pub(crate) fn doctor() -> Vec<agora_node::doctor::Check> {
    let Some(named) = agora_platform::namespaces_profile_program(NAME) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !agora_platform::root_owned_program(&named) {
        out.push(agora_node::doctor::Check {
            id: "confined-namespaces-profile-writable",
            status: agora_node::doctor::Status::Warn,
            detail: named.display().to_string(),
            args: Vec::new(),
        });
    }
    let Ok(own) = agora_platform::own_program() else {
        return out;
    };
    let same = std::fs::canonicalize(&named)
        .is_ok_and(|n| std::fs::canonicalize(&own).is_ok_and(|o| n == o));
    if !same {
        out.push(agora_node::doctor::Check {
            id: "confined-namespaces-profile-moved",
            status: agora_node::doctor::Status::Warn,
            detail: named.display().to_string(),
            args: vec![("program", own.display().to_string())],
        });
    }
    out.extend(node_replaced_check(
        same,
        crate::frontdoor::node_process(&crate::home()),
        agora_platform::program_replaced,
    ));
    out
}

/// t-4575: the line for a running node whose program file was replaced since it started, when the profile names this program (a
/// profile naming another already says to run the step again and restart the node). One cause, one line.
fn node_replaced_check(
    same: bool,
    node: Option<u32>,
    replaced: impl Fn(u32) -> bool,
) -> Option<agora_node::doctor::Check> {
    let pid = node.filter(|p| same && replaced(*p))?;
    Some(agora_node::doctor::Check {
        id: "confined-namespaces-node-replaced",
        status: agora_node::doctor::Status::Warn,
        detail: pid.to_string(),
        args: Vec::new(),
    })
}

/// Where `prepare-folder` keeps what each folder had before (t-2858): one line per folder it changed, `PATH\tBEFORE\tAFTER` (the
/// folder resolved; its permissions before, which `--undo` puts back; and what the fit left, empty until known). In the node's home,
/// which confined agents are not given. Windows names and SDDL hold no tab or line break. Read, changed and written whole, with no lock:
/// the person runs this by hand, and two runs at the same moment could lose one record.
fn record_file() -> PathBuf {
    crate::home().join("confinement").join("prepared-folders")
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    path: String,
    before: String,
    after: String,
}

fn parse_records(text: &str) -> Vec<Record> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let (path, before) = (f.next()?, f.next()?);
            (!path.is_empty() && !before.is_empty()).then(|| Record {
                path: path.to_string(),
                before: before.to_string(),
                after: f.next().unwrap_or("").to_string(),
            })
        })
        .collect()
}

fn records_text(records: &[Record]) -> String {
    records
        .iter()
        .map(|r| format!("{}\t{}\t{}\n", r.path, r.before, r.after))
        .collect()
}

fn read_records(file: &Path) -> std::io::Result<Vec<Record>> {
    match std::fs::read_to_string(file) {
        Ok(t) => Ok(parse_records(&t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Written whole and flushed before it replaces the old file, so a record is on disk before the folder changes.
fn write_records(file: &Path, records: &[Record]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("new");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(records_text(records).as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, file)
}

fn same_folder(record: &Record, path: &Path) -> bool {
    agora_platform::same_path_text(Path::new(&record.path), path)
}

/// `agora confinement prepare-folder PATH [--undo]` (t-2858, ADR-0050 Amendment B decision 2): fits the folder PATH for confined
/// agents, or with `--undo` puts back what it had. Agora never does this by itself; the person runs it once per folder.
pub(crate) fn prepare_folder(say: &Say, path: Option<&str>, undo: bool) -> ExitCode {
    let Some(path) = path else {
        say.err(key!("cli-usage"), &[]);
        return ExitCode::from(2);
    };
    let result = if undo {
        undo_folder(say, Path::new(path))
    } else {
        fit_folder(say, Path::new(path))
    };
    match result {
        Ok(code) => code,
        Err(refusal) => {
            say.err(
                key!("cli-confinement-folder-refused"),
                &[
                    ("reason", refusal.token().into()),
                    ("path", path.to_string().into()),
                ],
            );
            ExitCode::from(1)
        }
    }
}

fn fit_folder(say: &Say, path: &Path) -> Result<ExitCode, PrepareRefusal> {
    let state = agora_platform::confined_folder_state(path)?;
    let shown = state.path.display().to_string();
    if state.refusal.is_none() {
        say.out(
            key!("cli-confinement-folder-fits"),
            &[("path", shown.into())],
        );
        return Ok(ExitCode::SUCCESS);
    }
    // The record goes to disk before anything changes. A folder fitted before keeps its first record: that is what it had.
    let file = record_file();
    let mut records = read_records(&file).map_err(|_| PrepareRefusal::Unreadable)?;
    let known = records.iter().position(|r| same_folder(r, &state.path));
    let at = match known {
        Some(i) => i,
        None => {
            records.push(Record {
                path: state.path.to_string_lossy().into_owned(),
                before: state.acl.clone(),
                after: String::new(),
            });
            write_records(&file, &records).map_err(|_| PrepareRefusal::Unreadable)?;
            records.len() - 1
        }
    };
    let after = match agora_platform::fit_confined_folder(&state) {
        Ok(a) => a,
        Err(e) => {
            // Nothing changed: a record of a change that never happened would let `--undo` apply it later.
            let unchanged = agora_platform::confined_folder_state(&state.path)
                .is_ok_and(|s| s.acl == state.acl);
            if known.is_none() && unchanged {
                records.remove(at);
                let _ = write_records(&file, &records);
            }
            return Err(e);
        }
    };
    records[at].after.clone_from(&after);
    let kept = write_records(&file, &records).is_ok();
    say.out(
        key!("cli-confinement-folder-fitted"),
        &[
            ("path", shown.into()),
            ("before", state.acl.into()),
            ("after", after.into()),
            ("record", file.display().to_string().into()),
        ],
    );
    if !kept {
        say.err(
            key!("cli-confinement-folder-record-unsaved"),
            &[("record", file.display().to_string().into())],
        );
    }
    // The same walk a confined start runs: a folder below with entries of its own may still be refused.
    let again = agora_platform::confined_folder_state(&state.path)?;
    match again.refusal {
        None => Ok(ExitCode::SUCCESS),
        Some((below, why)) => {
            say.err(
                key!("cli-confinement-folder-still-refused"),
                &[
                    ("path", below.display().to_string().into()),
                    ("reason", why.token().into()),
                ],
            );
            Ok(ExitCode::from(1))
        }
    }
}

fn undo_folder(say: &Say, path: &Path) -> Result<ExitCode, PrepareRefusal> {
    let resolved =
        agora_platform::canonicalize_plain(path).map_err(|_| PrepareRefusal::NotFolder)?;
    let file = record_file();
    let mut records = read_records(&file).map_err(|_| PrepareRefusal::Unreadable)?;
    let at = records
        .iter()
        .position(|r| same_folder(r, &resolved))
        .ok_or(PrepareRefusal::NoRecord)?;
    let r = records.remove(at);
    let after = (!r.after.is_empty()).then_some(r.after.as_str());
    let now = agora_platform::restore_confined_folder(&resolved, &r.before, after)?;
    let kept = write_records(&file, &records).is_ok();
    say.out(
        key!("cli-confinement-folder-restored"),
        &[
            ("path", resolved.display().to_string().into()),
            ("after", now.into()),
        ],
    );
    if !kept {
        say.err(
            key!("cli-confinement-folder-record-unsaved"),
            &[("record", file.display().to_string().into())],
        );
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// t-4575: the doctor asks for the node's restart only when the profile names this program, a node runs, and its program was
    /// replaced since it started.
    #[test]
    fn a_node_running_a_replaced_program_is_told_to_restart_only_when_the_profile_names_this_one() {
        let line = node_replaced_check(true, Some(42), |p| p == 42);
        let line = line.as_ref().map(|c| (c.id, c.status, c.detail.as_str()));
        assert_eq!(
            line,
            Some((
                "confined-namespaces-node-replaced",
                agora_node::doctor::Status::Warn,
                "42"
            ))
        );
        assert!(node_replaced_check(true, Some(42), |_| false).is_none());
        assert!(node_replaced_check(true, None, |_| true).is_none());
        // A profile naming another program has its own line, which already says to restart the node.
        assert!(node_replaced_check(false, Some(42), |_| true).is_none());
    }

    #[test]
    fn records_read_back_as_written_and_skip_what_is_not_one() {
        let records = vec![
            Record {
                path: r"\\?\D:\code\a".into(),
                before: "D:AI(A;OICIID;0x1301bf;;;AU)".into(),
                after: "D:PAI(A;OICI;FA;;;SY)".into(),
            },
            Record {
                path: r"\\?\D:\code\b".into(),
                before: "D:P(A;;FA;;;SY)".into(),
                after: String::new(),
            },
        ];
        let text = records_text(&records);
        assert_eq!(parse_records(&text), records);
        let noisy = format!("\n\t\tx\nonly-a-path\n{text}");
        assert_eq!(parse_records(&noisy), records);
    }
}
