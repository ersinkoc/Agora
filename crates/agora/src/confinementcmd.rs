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
    let node = crate::frontdoor::node_process(&crate::home());
    // The program confined agents start from is the running local service's, not this command's: the login services may run the
    // root-owned copy the profile names while the person's own copy, which `agora doctor` was typed as, is another file.
    let checked = checked_program(node.and_then(agora_platform::process_program), own);
    let moved = ProfileMoved::find(Some(named), &checked, agora_platform::root_owned_program);
    let same = moved.is_none();
    if let Some(m) = moved {
        out.push(agora_node::doctor::Check {
            id: MOVED,
            status: agora_node::doctor::Status::Warn,
            detail: m.named.display().to_string(),
            args: vec![("program", m.program.display().to_string())],
        });
    }
    out.extend(node_replaced_check(
        same,
        node,
        agora_platform::program_replaced,
    ));
    out
}

/// The program the doctor holds the namespaces profile against: the running local service's (`node`), else this one (`own`).
fn checked_program(node: Option<PathBuf>, own: PathBuf) -> PathBuf {
    node.unwrap_or(own)
}

/// The doctor's code for a profile that names another program than this one.
const MOVED: &str = "confined-namespaces-profile-moved";

/// ADR-0151 Amendment A (t-6046): the program the namespaces profile names, if this system has such a profile: the root step's copy
/// a root-step note must install over.
pub(crate) fn profile_program() -> Option<PathBuf> {
    agora_platform::namespaces_profile_program(NAME)
}

/// The names of the registered login services (as [`crate::servicecmd::registered_programs`] gives them) that run `program`, written
/// however their registration writes it.
pub(crate) fn services_running(
    services: &[(String, Option<PathBuf>)],
    program: &Path,
) -> Vec<String> {
    let canonical = std::fs::canonicalize(program).ok();
    let runs = |p: &Path| {
        p == program || canonical.is_some() && std::fs::canonicalize(p).ok() == canonical
    };
    services
        .iter()
        .filter(|(_, p)| p.as_deref().is_some_and(runs))
        .map(|(n, _)| n.clone())
        .collect()
}

/// t-5157: the profile `enable-namespaces` wrote names another program than the one running (an update or an install moved it), so
/// confined agents start without namespaces of their own until the root step is run again. The doctor says so
/// ([`MOVED`]); `agora update` ends its output with [`ProfileMoved::say`] and the node logs [`ProfileMoved::log_line`] at its start,
/// since nobody runs the doctor after an update.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProfileMoved {
    /// The program the profile names.
    named: PathBuf,
    /// This program.
    program: PathBuf,
    /// Whether this program is a root-owned install, which `enable-namespaces` takes; a program its user owns it refuses
    /// (`program_writable`), so the step is then a root-owned copy at the path the profile names, and the node run from it.
    root_owned: bool,
}

impl ProfileMoved {
    /// Whether the profile, naming `named` (`None`: there is no profile of this command's), names another program than `own`.
    pub(crate) fn find(
        named: Option<PathBuf>,
        own: &Path,
        root_owned: impl Fn(&Path) -> bool,
    ) -> Option<Self> {
        let named = named?;
        let same = std::fs::canonicalize(&named)
            .is_ok_and(|n| std::fs::canonicalize(own).is_ok_and(|o| n == o));
        (!same).then(|| Self {
            root_owned: root_owned(own),
            named,
            program: own.to_path_buf(),
        })
    }

    /// The check for this machine: the system's profile and the running program.
    pub(crate) fn here() -> Option<Self> {
        let own = agora_platform::own_program().ok()?;
        Self::find(
            agora_platform::namespaces_profile_program(NAME),
            &own,
            agora_platform::root_owned_program,
        )
    }

    /// The program the profile names.
    pub(crate) fn named(&self) -> &Path {
        &self.named
    }

    /// t-6046: what is left after an update when the login services run the root-owned copy the profile names and this update
    /// replaced the person's own copy (a user-owned program): the install line, unless that copy already says it is `wanted`, then the
    /// restart of those services. `None` (the caller says [`Self::say`]'s line) for a root-owned program, when no registered service
    /// runs the named copy, or when this system names no restart command.
    pub(crate) fn root_step(
        &self,
        services: &[(String, Option<PathBuf>)],
        root_version: impl FnOnce() -> Option<String>,
        wanted: &str,
        restart: impl Fn(&[String]) -> Option<String>,
    ) -> Option<RootStep> {
        if self.root_owned {
            return None;
        }
        let names = self.services_running_named(services);
        if names.is_empty() {
            return None;
        }
        let restart = restart(&names)?;
        let install = (root_version().as_deref() != Some(wanted)).then(|| self.command());
        Some(RootStep { install, restart })
    }

    /// The names of the registered login services (as [`Self::root_step`] takes them) that run the program the profile names.
    pub(crate) fn services_running_named(
        &self,
        services: &[(String, Option<PathBuf>)],
    ) -> Vec<String> {
        services_running(services, &self.named)
    }

    /// The exact command that gives confined agents their namespaces again.
    pub(crate) fn command(&self) -> String {
        let (named, program) = (self.named.display(), self.program.display());
        if self.root_owned {
            format!("sudo {program} confinement enable-namespaces {program}")
        } else {
            format!("sudo install -o root -g root -m 0755 {program} {named}")
        }
    }

    /// The line `agora update` ends with.
    pub(crate) fn say(&self, say: &Say) {
        crate::out_line(&self.text(say));
    }

    fn text(&self, say: &Say) -> String {
        say.text(
            if self.root_owned {
                key!("cli-update-namespaces-profile-moved")
            } else {
                key!("cli-update-namespaces-profile-copy")
            },
            &[
                ("named", self.named.display().to_string().into()),
                ("program", self.program.display().to_string().into()),
                ("command", self.command().into()),
            ],
        )
    }

    /// The node's log line at its start: the doctor's code, the two programs, and the command.
    pub(crate) fn log_line(&self) -> String {
        format!(
            "confinement: {MOVED}: profile={} program={} run: {}",
            self.named.display(),
            self.program.display(),
            self.command()
        )
    }
}

/// t-6046: an update's last lines on a machine whose login services run the root-owned copy ([`ProfileMoved::root_step`]).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RootStep {
    /// The administrator's install line; `None` when that copy already is the new version.
    install: Option<String>,
    /// The command that restarts the services that run it.
    restart: String,
}

impl RootStep {
    pub(crate) fn needs_install(&self) -> bool {
        self.install.is_some()
    }

    /// ADR-0151 Amendment A (t-6046): what `agora update` leaves in `home` for the node to report, so a window shows the step too:
    /// the note for `wanted` and the install line while the install is owed, else no note (a later update replaces or removes it). A
    /// note that cannot be written leaves the lines above as the only word: the update itself has succeeded.
    pub(crate) fn leave_note(step: Option<&Self>, home: &Path, wanted: &str) {
        let written = match step.and_then(|s| s.install.as_deref()) {
            Some(install) => agora_node::root_step::write(home, wanted, install).map(drop),
            None => agora_node::root_step::remove(&agora_node::root_step::note_path(home)),
        };
        if let Err(e) = written {
            agora_node::log_line!("root-step: note not written: {}", e.kind());
        }
    }

    /// One line for the install, when it is owed, then one for the restart.
    pub(crate) fn say(&self, say: &Say) {
        for line in self.lines(say) {
            crate::out_line(&line);
        }
    }

    fn lines(&self, say: &Say) -> Vec<String> {
        let restart = [("command", self.restart.clone().into())];
        match &self.install {
            Some(install) => vec![
                say.text(
                    key!("cli-update-root-step"),
                    &[("command", install.clone().into())],
                ),
                say.text(key!("cli-update-root-step-restart"), &restart),
            ],
            None => vec![say.text(key!("cli-update-root-step-done"), &restart)],
        }
    }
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

/// `agora confinement forget-programs` (ADR-0050 Amendment F, t-10854): takes the program readers entry off every program tree the
/// node keeps open to its confined agents (Windows), each checked to be the folder that was granted, and says what it did with each.
/// Refused while a confined agent runs (stop them first); nothing to do elsewhere than Windows or where nothing is kept.
pub(crate) fn forget_programs(say: &Say, data_dir: &Path) -> ExitCode {
    let file = data_dir.join(agora_node::sandbox::PROGRAM_READERS_FILE);
    match agora_platform::forget_program_reads(&file) {
        Ok(done) => {
            let each = [
                (&done.forgotten, key!("cli-confinement-programs-forgotten")),
                (&done.gone, key!("cli-confinement-programs-gone")),
                (&done.replaced, key!("cli-confinement-programs-replaced")),
                (&done.failed, key!("cli-confinement-programs-failed")),
            ];
            for (paths, sentence) in each {
                for p in paths {
                    say.out(sentence, &[("path", p.display().to_string().into())]);
                }
            }
            if each.iter().all(|(paths, _)| paths.is_empty()) {
                say.out(key!("cli-confinement-programs-none"), &[]);
            }
            if done.failed.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
            say.err(key!("cli-confinement-programs-agents-running"), &[]);
            ExitCode::from(1)
        }
        Err(_) => {
            say.err(
                key!("cli-confinement-programs-unreadable"),
                &[("path", file.display().to_string().into())],
            );
            ExitCode::from(1)
        }
    }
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
        say.usage_error();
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

    /// t-6046: gmktec's 0.3.66 update. The services run the root-owned copy the profile names and the update replaced the person's
    /// own copy: two lines, the install and the restart; only the restart once that copy is already the new version; the old
    /// paragraph when no service runs that copy, for a root-owned program, or with no restart command to name.
    #[test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    fn an_update_beside_a_root_owned_copy_ends_with_the_install_and_the_restart() {
        let moved = |root_owned| ProfileMoved {
            named: PathBuf::from("/usr/libexec/agora-step/agora"),
            program: PathBuf::from("/home/u/.local/bin/agora"),
            root_owned,
        };
        let services = vec![
            (
                "agora-node".to_string(),
                Some(PathBuf::from("/usr/libexec/agora-step/agora")),
            ),
            (
                "agora-standby".to_string(),
                Some(PathBuf::from("/usr/libexec/agora-step/agora")),
            ),
        ];
        let restart = |n: &[String]| Some(format!("restart {}", n.join(" ")));
        let old = || Some("0.3.65".to_string());
        let step = moved(false)
            .root_step(&services, old, "0.3.66", restart)
            .expect("the services run the root copy");
        let install = "sudo install -o root -g root -m 0755 /home/u/.local/bin/agora /usr/libexec/agora-step/agora";
        assert_eq!(
            step,
            RootStep {
                install: Some(install.into()),
                restart: "restart agora-node agora-standby".into(),
            }
        );
        let en = Say(agora_i18n::Catalog::english());
        assert_eq!(
            step.lines(&en),
            vec![
                format!("One step left: run this as administrator: `{install}`"),
                "Then restart the local service: `restart agora-node agora-standby`".to_string(),
            ]
        );
        for line in step.lines(&Say(agora_i18n::Catalog::turkish())) {
            assert!(!line.contains("cli-update-"), "{line}");
        }
        // ADR-0151 Amendment A: the update leaves the note the node reports, in its own home (a scratch one here).
        let home =
            std::env::temp_dir().join(format!("agora-root-step-note-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let reader = agora_node::root_step::Source {
            note: agora_node::root_step::note_path(&home),
            named: Some(PathBuf::from("/usr/libexec/agora-step/agora")),
        };
        RootStep::leave_note(Some(&step), &home, "0.3.66");
        assert_eq!(
            reader.step("0.3.65"),
            Some(("0.3.66".into(), install.into()))
        );
        // The root copy already says it is the new version (someone ran the install): only the restart.
        let done = moved(false)
            .root_step(&services, || Some("0.3.66".into()), "0.3.66", restart)
            .unwrap();
        // Once the install is not owed, or the services no longer run the root copy, no note is left.
        RootStep::leave_note(Some(&done), &home, "0.3.66");
        assert!(!reader.note.exists());
        RootStep::leave_note(Some(&step), &home, "0.3.66");
        RootStep::leave_note(None, &home, "0.3.66");
        assert!(!reader.note.exists());
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(done.install, None);
        assert_eq!(done.lines(&en).len(), 1);
        assert!(done.lines(&en)[0].ends_with("`restart agora-node agora-standby`"));
        // A copy that cannot say its version is not taken as the new one.
        assert!(moved(false)
            .root_step(&services, || None, "0.3.66", restart)
            .unwrap()
            .install
            .is_some());
        // Only the services that run the named copy are restarted.
        let mixed = vec![
            services[0].clone(),
            (
                "agora-hub".to_string(),
                Some(PathBuf::from("/home/u/.local/bin/agora")),
            ),
            ("agora-standby".to_string(), None),
        ];
        assert_eq!(
            moved(false)
                .root_step(&mixed, old, "0.3.66", restart)
                .unwrap()
                .restart,
            "restart agora-node"
        );
        // The old paragraph otherwise.
        let elsewhere = vec![("agora-node".to_string(), Some(PathBuf::from("/opt/agora")))];
        assert_eq!(
            moved(false).root_step(&elsewhere, old, "0.3.66", restart),
            None
        );
        assert_eq!(moved(false).root_step(&[], old, "0.3.66", restart), None);
        assert_eq!(
            moved(true).root_step(&services, old, "0.3.66", restart),
            None
        );
        assert_eq!(
            moved(false).root_step(&services, old, "0.3.66", |_| None),
            None
        );
    }

    /// The doctor holds the profile against the running local service's program, not its own: on a machine whose login services run
    /// the root-owned copy the profile names, `agora doctor` typed as the person's own copy has nothing to say (gmktec, 0.3.82).
    #[test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    fn the_doctor_checks_the_profile_against_the_running_services_program() {
        let dir = std::env::temp_dir().join(format!("agora-profile-node-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (own, step) = (dir.join("agora"), dir.join("agora-step"));
        std::fs::write(&own, b"mine").unwrap();
        std::fs::write(&step, b"root's").unwrap();
        let moved = |node: Option<PathBuf>| {
            ProfileMoved::find(
                Some(step.clone()),
                &checked_program(node, own.clone()),
                |_| true,
            )
        };
        // The service runs the copy the profile names: nothing to say.
        assert_eq!(moved(Some(step.clone())), None);
        // It runs another copy, or none runs: this program is held against the profile, as before.
        assert!(moved(Some(own.clone())).is_some());
        assert!(moved(None).is_some());
        // What a running process's program is, read from the system (Linux; elsewhere nothing, and the doctor uses its own).
        let here = agora_platform::process_program(std::process::id());
        if cfg!(target_os = "linux") {
            assert_eq!(
                here.map(|p| std::fs::canonicalize(p).unwrap()),
                Some(std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap())
            );
        } else {
            assert_eq!(here, None);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-5157: a profile in a temporary folder (never `/etc`) naming another program makes `agora update`'s last line and the node's
    /// start line; one naming this program, or none at all, makes neither.
    #[test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    fn a_profile_naming_another_program_is_said_after_an_update_and_at_the_node_start() {
        let dir = std::env::temp_dir().join(format!("agora-t5157-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("profiles")).unwrap();
        let own = dir.join("agora");
        let other = dir.join("agora-step");
        std::fs::write(&own, b"new").unwrap();
        std::fs::write(&other, b"old").unwrap();
        let (own, other) = (
            std::fs::canonicalize(&own).unwrap(),
            std::fs::canonicalize(&other).unwrap(),
        );
        let profiles = dir.join("profiles");
        let write = |program: &Path| match agora_platform::namespaces_profile_text(NAME, program) {
            Some(text) => {
                std::fs::write(profiles.join(NAME), text).unwrap();
                true
            }
            None => false,
        };
        let find = |root_owned: bool| {
            ProfileMoved::find(
                agora_platform::namespaces_profile_program_in(&profiles, NAME),
                &own,
                |_| root_owned,
            )
        };
        // No profile: nothing to say.
        assert_eq!(find(true), None);
        // No such profile on this system (not Linux): nothing more to check.
        if !write(&other) {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let en = Say(agora_i18n::Catalog::english());
        // A root-owned program: the root step again, for it.
        let moved = find(true).expect("the profile names another program");
        let step = format!(
            "sudo {} confinement enable-namespaces {}",
            own.display(),
            own.display()
        );
        let text = moved.text(&en);
        assert!(text.contains(&step), "{text}");
        assert!(text.contains(&other.display().to_string()), "{text}");
        assert!(!text.contains("cli-update-"), "{text}");
        assert_eq!(
            moved.log_line(),
            format!(
                "confinement: confined-namespaces-profile-moved: profile={} program={} run: {step}",
                other.display(),
                own.display()
            )
        );
        // A program its user owns, which no profile may name: a root-owned copy at the path the profile names.
        let copy = format!(
            "sudo install -o root -g root -m 0755 {} {}",
            own.display(),
            other.display()
        );
        let moved = find(false).expect("the profile names another program");
        let text = moved.text(&en);
        assert!(text.contains(&copy), "{text}");
        assert!(
            text.contains(&format!("{} service install", other.display())),
            "{text}"
        );
        assert!(moved.log_line().ends_with(&format!("run: {copy}")));
        let tr = moved.text(&Say(agora_i18n::Catalog::turkish()));
        assert!(tr.contains(&copy) && !tr.contains("cli-update-"), "{tr}");
        // A profile naming this program: nothing to say.
        assert!(write(&own));
        assert_eq!(find(true), None);
        assert_eq!(find(false), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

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
