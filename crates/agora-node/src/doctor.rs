//! `agora doctor`: checks the things that most often explain "it does not work" and reports each as a stable
//! id, a status and a short machine detail (docs/design/observability.md). No user-facing sentences here: the
//! CLI renders them from `locales/`. Nothing secret is collected: paths, versions and counts only.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_protocol::v1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Works, but something worth knowing (no node running, an agent not installed).
    Warn,
    /// Agora cannot do its job on this machine until this is fixed.
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// Stable id, also the suffix of the locale key (`doctor-<id>`).
    pub id: &'static str,
    pub status: Status,
    /// Version, path, count or name, whatever the sentence needs as `$detail`.
    pub detail: String,
    /// More named values for the sentence, beside `$detail` (an agent kind's `$program` and `$from`).
    pub args: Vec<(&'static str, String)>,
}

/// t-6454: the cards of this machine's board that the node could not read and set aside beside its store: `board-rows-aside` (detail:
/// how many, `path`: the file) when there are any, `board-rows-aside-unreadable` (detail: the file) when the file cannot be read, never
/// a silent zero.
pub(crate) fn board_rows_aside(data_dir: &std::path::Path) -> Option<Check> {
    let path = data_dir
        .join(crate::mesh_server::rows_aside::FILE)
        .display()
        .to_string();
    match crate::mesh_server::rows_aside::count(data_dir) {
        Ok(0) => None,
        Ok(n) => Some(Check {
            args: vec![("path", path)],
            ..check("board-rows-aside", Status::Warn, n.to_string())
        }),
        Err(_) => Some(check("board-rows-aside-unreadable", Status::Warn, path)),
    }
}

/// t-19520: `accounts-left` (detail: the folder) for each folder that looks like an account's and belongs to none: it may hold a login.
pub(crate) fn accounts_left(data_dir: &std::path::Path) -> Vec<Check> {
    crate::accounts::AccountStore::in_data(data_dir)
        .nobodys()
        .into_iter()
        .map(|p| check("accounts-left", Status::Warn, p.display().to_string()))
        .collect()
}

/// t-15500: `board-team-aside` (detail: the project; `member`, `field`, `path`: the store as it was) for each team member the board could
/// not read, who has no role since, and `board-team-part-aside` (no `member`) for each other part of a team. The file they are listed in
/// is `list`; one that cannot be read is said (`board-team-aside-unreadable`), never a silent zero.
pub(crate) fn board_team_aside(data_dir: &std::path::Path) -> Vec<Check> {
    use crate::mesh_server::team_aside::{kept, shown, FILE};
    let list = data_dir.join(FILE).display().to_string();
    let Ok(rows) = kept(data_dir) else {
        return vec![check("board-team-aside-unreadable", Status::Warn, list)];
    };
    rows.into_iter()
        .map(|(row, store)| {
            let mut args = vec![
                ("field", shown(&row.field)),
                ("path", data_dir.join(store).display().to_string()),
                ("list", list.clone()),
            ];
            let id = if row.member.is_empty() {
                "board-team-part-aside"
            } else {
                args.push(("member", shown(&row.member)));
                "board-team-aside"
            };
            Check {
                args,
                ..check(id, Status::Warn, shown(&row.project))
            }
        })
        .collect()
}

/// ADR-0050 Amendment D (t-10581 S3): `hook-grant-kept` (detail: the agent's SID; `reason`: the platform's stable code; `pid`: the
/// process holding its job, empty where the record names none) for each hooks file grant the journal keeps (Windows). A grant a running
/// process holds is a note (the local service's own live runs, or an older one still ending); any other is kept until something changes
/// and is worth looking at.
pub(crate) fn hook_grants_kept(data_dir: &std::path::Path) -> Vec<Check> {
    agora_platform::hook_grants_kept(&data_dir.join("hook-grants"))
        .into_iter()
        .map(|k| {
            let status = if k.reason == "holder-running" {
                Status::Ok
            } else {
                Status::Warn
            };
            Check {
                args: vec![
                    ("reason", k.reason.to_string()),
                    ("pid", k.holder.map(|p| p.to_string()).unwrap_or_default()),
                ],
                ..check("hook-grant-kept", status, k.sid)
            }
        })
        .collect()
}

/// ADR-0050 Amendment F (t-10854): `program-read-kept` (detail: the folder) for each program tree the machine keeps open to its
/// confined agents' program readers SID (Windows). A note, so the owner sees what every confined agent may read; a Warn for one whose
/// grant was started and not seen through (the next confined start that reads it grants it again). `program-reads-unreadable` when the
/// file cannot be read.
pub(crate) fn program_reads_kept(data_dir: &std::path::Path) -> Vec<Check> {
    match agora_platform::program_reads_kept(&data_dir.join(crate::sandbox::PROGRAM_READERS_FILE)) {
        Ok(kept) => kept
            .into_iter()
            .map(|k| {
                let status = if k.complete { Status::Ok } else { Status::Warn };
                check("program-read-kept", status, k.path.display().to_string())
            })
            .collect(),
        Err(_) => vec![check(
            "program-reads-unreadable",
            Status::Warn,
            data_dir
                .join(crate::sandbox::PROGRAM_READERS_FILE)
                .display()
                .to_string(),
        )],
    }
}

/// ADR-0189: `board-project-former-id` (detail: the id the board's store keeps a project under; `now`: the id this machine gives it now)
/// for each project the board left under a former id because the board already holds the project under its id now: never folded
/// silently, never merged.
pub(crate) fn board_project_former_id(data_dir: &std::path::Path) -> Vec<Check> {
    crate::mesh_server::former_keys(data_dir)
        .into_iter()
        .map(|(kept, now)| Check {
            args: vec![("now", now)],
            ..check("board-project-former-id", Status::Warn, kept)
        })
        .collect()
}

/// t-6599: `board-rows-aside-near-full` (detail: how full the file of cards set aside is, in percent; `path`: the file) from three
/// quarters of its limit: once full, a card the board cannot read keeps the whole board from opening until the owner clears it.
pub(crate) fn board_rows_aside_near_full(data_dir: &std::path::Path) -> Option<Check> {
    let limit = crate::mesh_server::rows_aside::LIMIT;
    let size = crate::mesh_server::rows_aside::size(data_dir).ok()??;
    (size.saturating_mul(4) >= limit.saturating_mul(3)).then(|| Check {
        args: vec![(
            "path",
            data_dir
                .join(crate::mesh_server::rows_aside::FILE)
                .display()
                .to_string(),
        )],
        ..check(
            "board-rows-aside-near-full",
            Status::Warn,
            (size.saturating_mul(100) / limit).min(100).to_string(),
        )
    })
}

/// t-2858: `confined-folder-unlabelable` (detail: the folder) when a confined start in `folder` would be refused for its label
/// (`label_failed`): this user may not change its owner and label (a data volume's default ACL, such as `D:`'s), and Agora never
/// gives itself that right. Checked on the folder itself, not its whole tree; nothing off Windows.
fn unlabelable_folder_check(folder: Option<&Path>) -> Option<Check> {
    let folder = folder?;
    agora_platform::folder_label_refused(folder).then(|| {
        check(
            "confined-folder-unlabelable",
            Status::Warn,
            folder.display().to_string(),
        )
    })
}

/// ADR-0172 decision 5: `github-gh-read-off` when the policy turns reading through `gh` off, then one line per binding (detail: the
/// project; `$repository_id`): `github-gh-binding`, or a warning when it cannot read now (`github-gh-binding-off`: the policy;
/// `github-gh-binding-no-gh`: no `gh` on the PATH).
fn gh_read_checks(data: &Path, off: bool, gh_found: bool) -> Vec<Check> {
    let mut out = Vec::new();
    if off {
        out.push(check("github-gh-read-off", Status::Ok, ""));
    }
    for b in crate::github::Config::load_gh_quiet(data) {
        let mut c = match (off, gh_found) {
            (true, _) => check("github-gh-binding-off", Status::Warn, b.project_id),
            (false, false) => check("github-gh-binding-no-gh", Status::Warn, b.project_id),
            (false, true) => check("github-gh-binding", Status::Ok, b.project_id),
        };
        c.args.push(("repository_id", b.repository_id.to_string()));
        out.push(c);
    }
    out
}

fn check(id: &'static str, status: Status, detail: impl Into<String>) -> Check {
    Check {
        id,
        status,
        detail: detail.into(),
        args: Vec::new(),
    }
}

pub struct Inputs {
    pub data_dir: PathBuf,
    pub socket: PathBuf,
    pub manifests_dir: PathBuf,
    /// `<AGORA_HOME>`: where `agora agent install` keeps the programs it installed.
    pub agora_home: PathBuf,
}

/// Is `program` runnable: an existing path, or found in a `PATH` directory.
pub fn on_path(program: &str) -> bool {
    locate(program).is_some()
}

/// Where `program` is: an existing path, or the file a `PATH` directory holds under that name. Only looks at the file system:
/// nothing is run and nothing is read from the file.
pub fn locate(program: &str) -> Option<PathBuf> {
    let p = Path::new(program);
    if p.components().count() > 1 {
        return p.is_file().then(|| p.to_path_buf());
    }
    // A name the node starts by another file's full path (on Windows, a `.cmd` shim such as `npx`) is installed when that file is.
    let started_as = agora_platform::program_path(program, None);
    if started_as != p {
        return started_as.is_file().then_some(started_as);
    }
    search(&std::env::var_os("PATH")?, program)
}

/// F66: as the launch searches the PATH, a file without the right to run is passed over for a later one that has it; only when none
/// can run is the first file named (the doctor then calls it broken).
fn search(paths: &std::ffi::OsStr, program: &str) -> Option<PathBuf> {
    let mut first = None;
    for dir in std::env::split_paths(paths) {
        let plain = dir.join(program);
        let exe = dir.join(format!("{program}.exe"));
        let file = if plain.is_file() {
            plain
        } else if cfg!(windows) && exe.is_file() {
            exe
        } else {
            continue;
        };
        if runnable(&file) {
            return Some(file);
        }
        first.get_or_insert(file);
    }
    first
}

/// Where an agent's program was found (ADR-0087 item 3 and 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// `agora agent install` put it under `<AGORA_HOME>/agents/bin`: the agent's folder name and its version.
    Agora(PathBuf, String),
    /// The user's own: a path, or a `PATH` directory.
    You(PathBuf),
}

impl Found {
    pub fn path(&self) -> &Path {
        match self {
            Found::Agora(p, _) | Found::You(p) => p,
        }
    }
}

/// Like [`locate`], but what `agora agent install` made under `<home>/agents/bin` comes first (only for a plain file name that the
/// installer's own records and checks accept, [`agora_adapters::agent_install::installed_program`]), then the user's `PATH`.
pub fn locate_in(home: &Path, program: &str) -> Option<Found> {
    if let Some(i) = agora_adapters::agent_install::installed_program(home, program) {
        return Some(Found::Agora(i.path, i.version));
    }
    locate(program).map(Found::You)
}

/// Like [`locate_in`], then (#1262) the kind's own install folders (`dirs`, from its manifest's `install_dirs`), searched after the
/// `PATH` for a plain program name: a node started from a service or a non-interactive shell may lack the folder a shell's start file
/// adds to the `PATH`.
pub fn locate_with(home: &Path, program: &str, dirs: &[PathBuf]) -> Option<Found> {
    locate_in(home, program).or_else(|| in_dirs(program, dirs).map(Found::You))
}

/// ADR-0069 Amendment B: diagnostic only. Call for a kind that cannot already start.
/// The returned label is always a fixed folder name and contains neither the user name nor the node's PATH.
pub fn find_program_outside_path(program: &str) -> Option<&'static str> {
    let home = crate::usage_files::home_dir();
    let path = std::env::var_os("PATH").unwrap_or_default();
    find_program_outside_path_in(
        program,
        home.as_deref(),
        &path,
        agora_platform::common_program_folders(),
    )
}

fn find_program_outside_path_in<'a>(
    program: &str,
    home: Option<&Path>,
    path: &std::ffi::OsStr,
    folders: &'a [&str],
) -> Option<&'a str> {
    folders.iter().copied().find(|label| {
        let folder = match label.strip_prefix("~/") {
            Some(relative) => {
                let Some(home) = home else { return false };
                home.join(relative)
            }
            None => PathBuf::from(label),
        };
        if !agora_platform::runnable_program_in(&folder, program) {
            return false;
        }
        let canonical = std::fs::canonicalize(&folder).unwrap_or(folder);
        !std::env::split_paths(path).any(|p| std::fs::canonicalize(&p).unwrap_or(p) == canonical)
    })
}

/// `program` (a plain name) in one of `dirs`, as the `PATH` search finds it.
fn in_dirs(program: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    if dirs.is_empty() || Path::new(program).components().count() != 1 {
        return None;
    }
    search(&std::env::join_paths(dirs).ok()?, program)
}

/// The program to start for `program`, as [`start_program`], and (#1262) the full path of the copy in one of the kind's install
/// folders when neither `agora agent install` nor the node's `PATH` has it.
pub fn start_program_with(home: &Path, program: &str, dirs: &[PathBuf]) -> String {
    let start = start_program(home, program);
    if start != program || locate(program).is_some() {
        return start;
    }
    in_dirs(program, dirs)
        .and_then(|p| p.to_str().map(str::to_string))
        .unwrap_or(start)
}

/// The program to start for `program`: the installed one's full path, else `program` unchanged.
pub fn start_program(home: &Path, program: &str) -> String {
    use agora_adapters::agent_install::{lookup_installed, Lookup};
    match lookup_installed(home, program) {
        Lookup::Installed(i) => i.path.to_str().map(str::to_string),
        Lookup::Unsafe => {
            // No secret here: only the program's file name.
            crate::log_line!("agent program {program:?} was installed by agora but its folder or file is not safe; using the PATH");
            None
        }
        Lookup::NotInstalled => None,
    }
    .unwrap_or_else(|| program.to_string())
}

/// An agent folder owns `program` but the installed copy failed its safety checks, so it is not used.
pub fn install_unsafe(home: &Path, program: &str) -> bool {
    agora_adapters::agent_install::lookup_installed(home, program)
        == agora_adapters::agent_install::Lookup::Unsafe
}

/// A file the owner may not run (ADR-0087 rung 1: "broken"): found, but without the execute bit. Where the platform has no such bit
/// the file counts as runnable.
fn runnable(file: &Path) -> bool {
    cfg!(windows)
        || std::fs::metadata(file)
            .map(|m| agora_platform::is_executable(&m))
            .unwrap_or(false)
}

pub fn run(inputs: &Inputs) -> Vec<Check> {
    run_reading(inputs).0
}

/// [`run`], and the one reading of the agent descriptions it made, for the checks its caller adds ([`holder_checks`]).
pub fn run_reading(inputs: &Inputs) -> (Vec<Check>, Reading) {
    let mut out = vec![check("version", Status::Ok, env!("CARGO_PKG_VERSION"))];

    out.push(if agora_platform::PTY_SUPPORTED {
        check("pty", Status::Ok, "")
    } else {
        check("pty", Status::Fail, std::env::consts::OS)
    });
    out.push(if agora_platform::LOCAL_SOCKETS_SUPPORTED {
        check("local-sockets", Status::Ok, "")
    } else {
        check("local-sockets", Status::Warn, std::env::consts::OS)
    });

    // `github-config-unreadable` / `github-config-invalid` (detail: the file): it is there and none of its connections is in force.
    if let Some(fault) = crate::github::Config::fault(&inputs.data_dir) {
        out.push(check(
            match fault {
                crate::github::ConfigFault::Unreadable => "github-config-unreadable",
                crate::github::ConfigFault::Invalid => "github-config-invalid",
            },
            Status::Warn,
            inputs.data_dir.join("github.toml").display().to_string(),
        ));
    }
    out.extend(
        crate::github::exposed_keys(&inputs.data_dir)
            .into_iter()
            .map(|path| {
                check(
                    "github-key-readable",
                    Status::Warn,
                    path.display().to_string(),
                )
            }),
    );

    // What the node's policy asks for, and whether this machine can do it (ADR-0047).
    let policy_file = inputs.data_dir.join(crate::daemon::POLICY_FILE);
    let policy = crate::daemon::read_policy(&policy_file);

    // ADR-0172 decision 5: reading through the machine's own `gh` login: the policy's value when it is off, and each binding, warned
    // when it cannot read (the policy is off, or no `gh` is on the PATH).
    out.extend(gh_read_checks(
        &inputs.data_dir,
        policy.gh_read_off,
        crate::github::gh::Gh::find().found(),
    ));
    // ADR-0047 decision 1: the strictest level any agent may have here (the default, or a project's or kind's line).
    let sandbox = policy.sandbox.strictest();
    let level = sandbox.level;
    // Whether the level the policy asks for can be enforced here (`worktree-offline` needs network rules too); with `off`, whether
    // confinement would be possible at all.
    let enforceable = if level == crate::sandbox::Level::Off {
        agora_platform::sandbox_supported()
    } else {
        sandbox.enforceable()
    };
    out.push(check(
        "sandbox",
        if enforceable {
            Status::Ok
        } else {
            Status::Warn
        },
        level.name(),
    ));
    // t-10728: what `worktree-offline` keeps an agent from here (Linux: TCP only, localhost too; refused below Landlock ABI 4).
    // Detail: the system, where it cannot.
    if level == crate::sandbox::Level::WorktreeOffline && agora_platform::sandbox_supported() {
        use agora_platform::OfflineConfinement as O;
        out.push(match agora_platform::offline_confinement() {
            O::Full => check("offline-full", Status::Ok, ""),
            O::NoIp => check("offline-tcp", Status::Warn, ""),
            O::None => check("offline-unsupported", Status::Warn, std::env::consts::OS),
        });
    }
    // ADR-0047 decision 1 (maintainer, 2026-11-30): a policy file the node cannot read refuses every start, since any line in it may
    // have confined the agent. Detail: the file.
    if policy.sandbox.is_unreadable() {
        out.push(check(
            "policy-unreadable",
            Status::Fail,
            policy_file.display().to_string(),
        ));
    }
    // ADR-0047 decision 1: each project's or kind's line, with its level (a line only raises the default for what it names).
    for (line, l) in policy.sandbox.lines() {
        out.push(check(
            "sandbox-line",
            Status::Ok,
            format!("{line} = {}", l.name()),
        ));
    }
    // Whatever the confinement: an unconfined terminal is the one a Store `pwsh` leaves (a confined one does not start it).
    out.extend(store_alias_check());
    // K19: a note where a shutdown is not announced to the node (Linux without logind); nothing off Linux, which has no such notice.
    out.extend(shutdown_notice_check(
        agora_platform::shutdown_notice_available(),
    ));
    if level != crate::sandbox::Level::Off {
        // ADR-0151: whether confined agents get namespaces of their own here (a private /dev/shm, their own terminal space).
        let namespaces = agora_platform::prepare_agent_namespaces();
        out.extend(policy_paths(&policy_file, namespaces));
        // ADR-0083: what keeps a confined agent off the user's other sockets here, and which variables the node leaves out.
        out.extend(socket_checks(&sandbox));
        out.extend(namespaces_check(std::env::consts::OS, namespaces));
        // ADR-0160 Amendment A: whether confined agents start through the holder (and outlive the node's restart).
        out.extend(hold_check(std::env::consts::OS, policy.sandbox.hold()));
        // The default-on commit: a keeper still running from before link version 7 cannot start confined agents, so until it is
        // replaced they start in the local service although the policy holds them. Not said when a newer one runs beside it or can
        // be started there (t-15499): agents that start now go to that one.
        let beside = crate::holder::room_beside(&inputs.agora_home);
        out.extend(hold_keeper_check(
            std::env::consts::OS,
            policy.sandbox.hold() && !beside,
            crate::holder_note::running_holders(&inputs.agora_home)
                .map(|h| (h.pid, h.version))
                .min_by_key(|h| h.1),
            crate::holder_note::keeper_without_confined_start(&inputs.agora_home),
        ));
        out.extend(shm_check(namespaces));
        out.extend(private_temp_check(
            agora_platform::private_temp_base().is_some(),
        ));
        // t-2858: the folder the doctor runs in (normally the project's), when a confined start there would be refused for its label
        // (`label_failed`, a data volume's default ACL): the one command that fits it, `agora confinement prepare-folder`.
        out.extend(unlabelable_folder_check(
            std::env::current_dir().ok().as_deref(),
        ));
        // t-817: Windows PowerShell 5.1 does not start confined (it reads the user's registry hive, which a confined agent is not
        // given), so the doctor says which shell a confined Shell runs instead (`%ComSpec%`, normally `cmd`).
        if std::env::consts::OS == "windows" {
            out.push(check(
                "confined-powershell",
                Status::Ok,
                agora_platform::default_shell(),
            ));
        }
        // ADR-0078: a confined agent commits with the identity the node copies from the person's git configuration.
        // F68: each `git config` read is time-limited like the version probe below, so a git that hangs cannot hold the doctor.
        if identity_missing_within(crate::gitconfig::key_command, GIT_TIMEOUT) {
            out.push(check("git-identity-missing", Status::Warn, ""));
        }
        // ADR-0082: where the control socket needs its token, a folder agents may read or write must not hold the token file.
        if agora_platform::CONTROL_TOKEN_REQUIRED {
            let file = crate::control_token::token_path(&inputs.socket);
            let file = std::path::absolute(&file).unwrap_or(file);
            if file.parent().is_some_and(Path::is_dir) {
                let mut probe = sandbox.clone();
                probe.control_token = Some(file.clone());
                if with_probe_profile(&probe, |p| probe.token_reachable(p)).unwrap_or(false) {
                    out.push(check(
                        "control-token-reachable",
                        Status::Fail,
                        file.display().to_string(),
                    ));
                }
            }
        }
        out.extend(protected_path_reachable(&sandbox, inputs));
    }
    out.extend(authority(&inputs.data_dir, &policy, now_ms()));

    out.push(match version_of("git", GIT_TIMEOUT) {
        Some(v) => check("git", Status::Ok, v),
        None => check("git", Status::Fail, ""),
    });

    out.push(data_dir(&inputs.data_dir));
    // #1150: registry agents' runner folders the node could not remove in full (`runner_folders::LEFT_SUFFIX`).
    let left =
        crate::runner_folders::left_count(&inputs.data_dir.join(crate::runner_folders::ROOT_NAME));
    if left > 0 {
        out.push(check("runner-folders-left", Status::Warn, left.to_string()));
    }
    if let Ok(entries) = crate::ledger::read_entries(&inputs.data_dir) {
        out.extend(
            entries
                .into_iter()
                .filter(|e| e.session_mismatch)
                .map(|e| check("session-mismatch", Status::Warn, e.agent_id)),
        );
    }
    out.extend(accounts_left(&inputs.data_dir));
    out.extend(board_rows_aside(&inputs.data_dir));
    out.extend(board_team_aside(&inputs.data_dir));
    out.extend(crate::mesh_server::kept_task_doctor_checks(
        &inputs.data_dir,
    ));
    out.extend(hook_grants_kept(&inputs.data_dir));
    out.extend(program_reads_kept(&inputs.data_dir));
    out.extend(board_rows_aside_near_full(&inputs.data_dir));
    out.extend(board_project_former_id(&inputs.data_dir));

    let node = node_check(&inputs.socket, &inputs.data_dir, NODE_ANSWER_WAIT);
    let running = node.id != "node" || node.status == Status::Ok;
    out.push(node);

    // Of a file that cannot be read only `policy-unreadable` is said.
    if !policy.sandbox.is_unreadable() {
        out.extend(policy_read_at_start(&policy_file, &inputs.socket, running));
    }
    // `folder-open` (detail: the data folder): other users get in, which the node's next start corrects. The folder agents' copies go in
    // has a check of its own ([`worktree_folder_checks`]).
    if agora_platform::folder_access(&inputs.data_dir)
        .is_ok_and(|a| a == agora_platform::FolderAccess::OpenToOthers)
    {
        out.push(check(
            "folder-open",
            Status::Warn,
            inputs.data_dir.display().to_string(),
        ));
    }
    // `ledger-unreadable` (detail: the file): it is there and is no ledger, by the rule the node's start has.
    if let Some(file) = crate::ledger::broken(&inputs.data_dir) {
        out.push(check(
            "ledger-unreadable",
            Status::Warn,
            file.display().to_string(),
        ));
    }
    // `link-ca-invalid` (detail: the file): the kept certificate of the hub is there and is none.
    let ca = inputs.agora_home.join("link").join("ca.pem");
    if std::fs::read(&ca)
        .is_ok_and(|bytes| !crate::cert_renew::holds_certificate(&String::from_utf8_lossy(&bytes)))
    {
        out.push(check(
            "link-ca-invalid",
            Status::Warn,
            ca.display().to_string(),
        ));
    }
    // ADR-0117 Amendment A: the signed detection-rule list, as the node reads it (only under `manifests.updates`).
    let rules =
        crate::manifests::rule_updates::kept(policy.manifest_updates, &inputs.agora_home, now_ms());
    // t-15947: read once, with the list the node uses, and handed to every check below.
    let reading = crate::manifests::read_all(&inputs.manifests_dir, rules.list());
    out.extend(manifest_checks(
        &reading,
        &inputs.agora_home,
        &policy.registry,
        // The node's own paths as far as they are known here: its data and manifests folders (`protected_path_reachable` too).
        &[inputs.data_dir.clone(), inputs.manifests_dir.clone()],
    ));
    out.extend(rule_list_checks(&rules, &inputs.agora_home, now_ms()));
    // ADR-0190 decision 1: for each kind with `[host]`, whether its program is hosted or runs on its screen rules, and why.
    out.extend(crate::host_probe::doctor_checks(
        &reading.loaded,
        &inputs.agora_home,
        &policy.registry,
        &[inputs.data_dir.clone(), inputs.manifests_dir.clone()],
    ));
    out.extend(credential_checks_of(
        &reading,
        &crate::credentials::SecretStore::in_data(&inputs.data_dir),
        &policy,
        level != crate::sandbox::Level::Off,
        |n| std::env::var(n).ok(),
    ));
    (out, reading)
}

/// How long each git command the doctor runs (`git --version`, the identity's `git config` reads) may take before it counts as not
/// working (F68).
const GIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
/// The most of `git --version`'s output kept (the rest is read and dropped): a version is one short line.
const VERSION_MAX: usize = 1024;
/// The most of a `git config` read kept: more than a value the node copies (`gitconfig::MAX_VALUE`), so a long one is still seen.
const KEY_MAX: usize = 4096;

/// `gitconfig::identity_missing` with each key's `git config` (made by `command`) run by [`output_within`]: one that does not end
/// in time reads as not set (F68).
fn identity_missing_within(
    command: impl Fn(&str) -> Option<Command>,
    timeout: std::time::Duration,
) -> bool {
    crate::gitconfig::identity_missing_with(|key| {
        let (status, out) = output_within(command(key)?, timeout, KEY_MAX).ok()?;
        crate::gitconfig::key_value(status, out)
    })
}

/// `<program> --version`, trimmed, when it ends successfully within `timeout` (at most `VERSION_MAX` bytes of it). F68: one that does
/// not end counts as not working ([`output_within`]).
fn version_of(program: &str, timeout: std::time::Duration) -> Option<String> {
    version_said(program, timeout).ok()
}

/// [`version_of`], distinguishing a failed command from an inconclusive timeout.
pub(crate) fn version_said(program: &str, timeout: std::time::Duration) -> Result<String, Missed> {
    let mut cmd = if program == "git" {
        agora_platform::git_command()
    } else {
        Command::new(program)
    };
    agora_platform::no_console_window(&mut cmd);
    cmd.arg("--version");
    let (status, bytes) = output_within(cmd, timeout, VERSION_MAX)?;
    if !status.success() {
        return Err(Missed::Failed(status));
    }
    Ok(String::from_utf8_lossy(&bytes).trim().to_string())
}

/// Why [`output_within`] (or [`version_said`]) has no answer.
#[derive(Debug)]
#[allow(dead_code)] // its fields are read only through `Debug`, by a test that says why
pub(crate) enum Missed {
    /// The program could not be started.
    Spawn(std::io::ErrorKind),
    /// Its output did not end in time.
    OutputOpen,
    /// Its output ended but it did not exit in time.
    NoExit,
    /// It ended unsuccessfully.
    Failed(std::process::ExitStatus),
}

/// Runs `cmd` (no input, no error output) and returns how it ended and the first `max` bytes of its output, when it ends within
/// `timeout`; output past `max` is read and dropped, so a program that writes a lot is neither stalled nor stored. F68: a program
/// that does not end in time (or a process it started that keeps its output open) is killed and `None` is returned, so the doctor
/// always returns: on Unix with its process group, on Windows the direct child is killed and reaped (`kill_process_tree`); the
/// caller's time limit holds either way.
pub(crate) fn output_within(
    mut cmd: Command,
    timeout: std::time::Duration,
    max: usize,
) -> Result<(std::process::ExitStatus, Vec<u8>), Missed> {
    use std::process::Stdio;
    agora_platform::own_process_group(&mut cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // A program just written (an update, an install, a test's script) can be "busy" while a child some thread of this process forked
    // before its file was closed has not exec'd yet (ETXTBSY): tried again within the caller's own limit, as `agent_install` does
    // (F2451's review), and the time spent waiting counts against that limit.
    let deadline = std::time::Instant::now() + timeout;
    let mut child = loop {
        match cmd.spawn() {
            Ok(c) => break c,
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(e) => return Err(Missed::Spawn(e.kind())),
        }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut kept = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let room = max.saturating_sub(kept.len());
                        kept.extend_from_slice(&buf[..n.min(room)]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = tx.send(kept);
        });
    }
    // The output to its end first, then the exit; the child is reaped only once it has ended, so the kill below still names it. Both
    // wait only for what is left of the limit after a busy program's retries (F2417).
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    let ended = match rx.recv_timeout(left) {
        Err(_) => Err(Missed::OutputOpen),
        Ok(bytes) => loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok((status, bytes)),
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                _ => break Err(Missed::NoExit),
            }
        },
    };
    if ended.is_err() {
        agora_platform::kill_process_tree(&mut child);
    }
    ended
}

/// ADR-0084, per kind whose manifest declares `credential_env`. Names only, never values, and no claim about whether the agent is
/// logged in: the node only knows whether it holds something to give.
/// - `credential` (detail: the kind; `$names`): the policy lists names for it and a value exists for them (stored, or in this
///   process's environment).
/// - `credential-none` (detail: the kind; `$name`: the one to suggest, `$confined`): nothing would be passed. A warning where agents are
///   confined (an agent may not see its own login there), a note otherwise.
/// - `credential-unlisted` (detail: the kind; `$names`): a value exists for its declared names but no policy line lets it receive them.
/// - `credential-refused` (detail: the kind; `$names`): the policy lists names the manifest does not declare; they are not passed.
/// - `credential-malformed` (detail: the kind): the `credentials.<kind>` line is malformed and passes nothing.
/// - `credential-environment` (detail: the kind; `$names`): ADR-0162 (b): names it is given that its shipped manifest takes on a
///   descriptor go in its environment, because a manifest in the folder replaced the kind without `credential_fd_env`.
/// - `credential-one-pipe` (detail: the kind; `$name`, `$names`): t-6741: the policy lists more than one login the kind reads from a
///   descriptor; a start passes one, so `$name` (the one the tool takes, `credential_fd_first`, else the first in the kind's own
///   `credential_env` order) goes on the pipe and `$names` are set nowhere.
fn credential_checks_of(
    reading: &Reading,
    store: &crate::credentials::SecretStore,
    policy: &crate::daemon::Policy,
    confined: bool,
    env: impl Fn(&str) -> Option<String>,
) -> Vec<Check> {
    let creds = crate::credentials::Credentials::new(store.clone(), policy.credentials.clone());
    let mut out = Vec::new();
    // The same lookup the launch path makes: a stored file counts only when it reads back as a well-formed value.
    let has = |n: &str| {
        store.get(n).is_some()
            || env(n).is_some_and(|v| crate::credentials::Secret::new(&v).is_ok())
    };
    for l in &reading.loaded {
        let Some(own) = l
            .manifest
            .accounts
            .as_ref()
            .map(|a| a.credential_env.clone())
            .filter(|n| !n.is_empty())
        else {
            continue;
        };
        let kind = l.manifest.kind.clone();
        let mut push = |id: &'static str, status: Status, names: String, name: &str| {
            let mut c = check(id, status, kind.clone());
            c.args = vec![
                ("names", names),
                ("name", name.to_string()),
                ("confined", confined.to_string()),
            ];
            out.push(c);
        };
        if policy.credentials_malformed.contains(&kind) {
            push("credential-malformed", Status::Warn, String::new(), &own[0]);
        }
        let refused = creds.undeclared(&kind, &own);
        if !refused.is_empty() {
            push(
                "credential-refused",
                Status::Warn,
                refused.join(", "),
                &own[0],
            );
        }
        let given: Vec<String> = creds
            .listed(&kind)
            .iter()
            .filter(|n| own.contains(n) && has(n))
            .cloned()
            .collect();
        if !given.is_empty() {
            push("credential", Status::Ok, given.join(", "), &own[0]);
            let fd_now = l
                .manifest
                .accounts
                .as_ref()
                .map(|a| a.credential_fd_env.clone())
                .unwrap_or_default();
            let shipped = shipped_fd_names(reading, &kind);
            let in_env: Vec<String> = given
                .iter()
                .filter(|n| shipped.contains(n) && !fd_now.contains_key(*n))
                .cloned()
                .collect();
            if agora_platform::PASSES_DESCRIPTORS && !in_env.is_empty() {
                push(
                    "credential-environment",
                    Status::Warn,
                    in_env.join(", "),
                    &own[0],
                );
            }
            // t-6741: a start passes one descriptor (the one the launch picks the same way); the others are set nowhere.
            let on_fd: Vec<&str> = given
                .iter()
                .filter(|n| fd_now.contains_key(*n))
                .map(String::as_str)
                .collect();
            let chosen = l
                .manifest
                .accounts
                .as_ref()
                .and_then(|a| a.descriptor_login(&on_fd));
            if let (true, Some(chosen)) = (
                agora_platform::PASSES_DESCRIPTORS && on_fd.len() > 1,
                chosen,
            ) {
                let rest: Vec<&str> = on_fd.iter().copied().filter(|n| *n != chosen).collect();
                push("credential-one-pipe", Status::Warn, rest.join(", "), chosen);
            }
            continue;
        }
        let unlisted: Vec<String> = own.iter().filter(|n| has(n)).cloned().collect();
        if !unlisted.is_empty() && creds.listed(&kind).is_empty() {
            push(
                "credential-unlisted",
                Status::Warn,
                unlisted.join(", "),
                &own[0],
            );
        } else {
            push(
                "credential-none",
                if confined { Status::Warn } else { Status::Ok },
                String::new(),
                &own[0],
            );
        }
    }
    out
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Who may make this machine act, as the node applies its policy file and trusted-devices file when it starts (the architecture
/// review's R1: setup and diagnostics state the effective rules, so nobody assumes a protection that is not configured).
/// - `signed-commands` (detail: the gated commands), `signed-commands-team` (no `signed_commands` line, but a device limited to
///   projects turns on the team default) or `signed-commands-none` (a note; detail: the policy file): whether commands routed through
///   the hub need a device-signed grant (ADR-0041). Without one, whoever controls the hub can send them (threat model T1); starting
///   an agent in a folder from the window is signed regardless (ADR-0052).
///   The detail spells out the effect class (ADR-0041 Amendment A): a line that gates any form of typing into a terminal agent gates
///   `terminal.input`, `agent.prompt` and `task.dispatch` alike, and all three are shown.
/// - `signed-commands-unparseable` (a warning; detail: the policy file): a `signed_commands` line without `=`, or with a value that is
///   not a list of command names, which makes the node gate every command that changes something until it is fixed.
/// - `typing-asks`, `typing-team-asks` (a device limited to projects keeps it so) or `typing-never-asks` (a note): whether typing into a
///   terminal agent through the hub asks for a grant each time, as `agora node typing ask|free` set it (ADR-0041 Amendment B, A2); not
///   said when no command is gated at all.
/// - `signed-detail` (the policy requires single approvals over `agora-approval-v2`) or `signed-detail-optional` (a warning; detail: the
///   policy file): whether a single approval must name the words the person read (ADR-0028 Amendment A). With the default a hub that
///   drops `signed_detail` on its way to a signer still gets an older answer taken; the line closes it.
/// - `devices` (detail: how many devices are trusted now; `$unlimited`: how many of them may act in every project) or `devices-none`.
/// - `skip-permissions` (detail: `allow`, `forbid` or `confined_only`; ADR-0059).
/// - `mesh-tell-idle` (detail: `on`, `off`, or the kinds it is limited to; ADR-0147): whether an agent between turns is told when mesh
///   messages wait for it, which types the node's fixed notice into it.
/// - `mesh-standby-off`, `mesh-standby-none` or `mesh-standby` (detail: the enrolled agents; ADR-0167), and `mesh-standby-budget` (a
///   warning; detail: the agents whose standby wakes stopped at the hour's budget, arg `limit`). With standby allowed,
///   `mesh-wake-terminal-off`, `-leader` or `-any` (ADR-0167 Amendment A): which terminal agents are woken without a per-run
///   enrollment. `mesh-wake-numbers` (args `seconds`, `wakes`; t-15546): the quiet time before a wake is typed and the wakes an hour.
/// - `mesh-wake-number-ignored` (a warning; detail: the line): a `mesh.wake_quiet` or `mesh.wakes_per_hour` out of its bounds or not
///   understood, so the usual number holds.
/// - `mesh-wake-resume-off`, `-leader` or `-any` (t-6322, ADR-0167 Amendment B): whether an agent whose session ended by itself is
///   resumed for mail; `mesh-resume-last` (detail: the agent; arg `minutes`): the latest such resume within a day; `mesh-resume-held`
///   (a warning; detail: the agents): those a bound held back within the hour.
/// - `mesh-host-restarted` (t-12464; a warning; detail: the agents): host kinds' runs started before this node was, which no wake
///   reaches until they are started again; `mesh-host-restarted-keeper` ([`say_keeper_first`]) when the machine's keeper is too old for a
///   new start to last.
/// - `mesh-stand` (t-6331; detail: the agents standing by in their `Stop` hook now), only when there are some.
/// - `signed-commands-misspelled` (a warning; detail: the key as written): a line the node did not understand whose key reads as `signed_commands`
///   misspelled (`signed_command`, `Signed_Commands`, `signed-commands`); as written it gates nothing.
/// - `policy-problems` (detail: how many lines the node did not understand; any of them forbids skipping permissions).
fn authority(data_dir: &Path, policy: &crate::daemon::Policy, now_ms: u64) -> Vec<Check> {
    let mut out = Vec::new();
    let signed = policy.effective_signed_commands();
    out.push(if signed.0.is_empty() {
        check(
            "signed-commands-none",
            Status::Warn,
            data_dir
                .join(crate::daemon::POLICY_FILE)
                .display()
                .to_string(),
        )
    } else if policy.signed_commands.0.is_empty() && policy.signed_unread.is_none() {
        check(
            "signed-commands-team",
            Status::Ok,
            signed.shown().join(", "),
        )
    } else {
        check("signed-commands", Status::Ok, signed.shown().join(", "))
    });
    // The step after t-3740: a `signed_commands` line without `=` gates everything that changes something until it is fixed (an
    // unreadable file is `policy-unreadable` already).
    if policy.signed_unread == Some(crate::daemon::SignedUnread::Line) {
        out.push(check(
            "signed-commands-unparseable",
            Status::Warn,
            data_dir
                .join(crate::daemon::POLICY_FILE)
                .display()
                .to_string(),
        ));
    }
    // agora-ac's N2: a line the node did not understand whose key reads as `signed_commands` misspelled gates nothing as written; named,
    // so the owner who meant some commands to be signed sees it (only named: reading it as `signed_commands` would be guesswork).
    for line in policy.problems.iter().filter(|l| misspelled_signed(l)) {
        out.push(check(
            "signed-commands-misspelled",
            Status::Warn,
            line.clone(),
        ));
    }
    // ADR-0041 Amendment B, A2 (t-3740): whether typing into a terminal agent asks each time, as `agora node typing` set it. With nothing
    // gated at all the line above already says so.
    if !signed.0.is_empty() {
        out.push(match crate::typing::typing_of(policy) {
            crate::typing::Typing::Asks | crate::typing::Typing::UnreadAsks(_) => {
                check("typing-asks", Status::Ok, "")
            }
            crate::typing::Typing::TeamAsks => check("typing-team-asks", Status::Ok, ""),
            crate::typing::Typing::NeverAsks => check("typing-never-asks", Status::Warn, ""),
        });
    }

    // ADR-0028 Amendment A: whether a single approval must name the words read; nothing else tells the owner the line exists.
    out.push(if policy.signed_detail_required {
        check("signed-detail", Status::Ok, "")
    } else {
        check(
            "signed-detail-optional",
            Status::Warn,
            data_dir
                .join(crate::daemon::POLICY_FILE)
                .display()
                .to_string(),
        )
    });

    let (entries, _) =
        crate::device_trust::read_entries(&data_dir.join(crate::approvals::TRUSTED_DEVICES_FILE));
    let live: Vec<&crate::device_trust::Entry> = entries
        .iter()
        .filter(|e| crate::device_trust::alive(&entries, e, now_ms))
        .collect();
    out.push(if live.is_empty() {
        check("devices-none", Status::Warn, "")
    } else {
        let unlimited = live
            .iter()
            .filter(|e| {
                crate::device_trust::effective_limit(&entries, &policy.device_projects, &e.id)
                    .is_none()
            })
            .count();
        let mut c = check("devices", Status::Ok, live.len().to_string());
        c.args = vec![("unlimited", unlimited.to_string())];
        c
    });
    // The hub's record refused because no device this machine trusts as the owner's signed it (white/agent-73, 0.3.52): this machine
    // would not follow a move of the hub, which nothing else says.
    if let Some((code, _, _, signer, _)) = crate::hub_record::last_untrusted(data_dir) {
        // t-11955: refused because this machine cannot read its revocations file, not for its signer: the file is what to fix.
        if code == agora_protocol::ErrorCode::DeviceTrustFileUnreadable.as_str() {
            out.push(check(
                "hub-record-trust-file",
                Status::Warn,
                crate::device_trust::REVOCATIONS_FILE.to_string(),
            ));
        } else {
            out.push(check(
                "hub-record-untrusted",
                Status::Warn,
                crate::device_trust::shown(&signer, 64),
            ));
        }
    }
    // t-6238 (the event resend audit's S5): the hub refused one of this machine's events (it holds another at that number), so the
    // node holds off before sending it again; the detail is the number. Written by the running node, cleared when it starts.
    if let Some(crate::link_state::LinkState::Down { code, param }) =
        crate::link_state::LinkState::read(data_dir)
    {
        if code == crate::link_state::EVENT_REFUSED {
            out.push(check("hub-event-refused", Status::Warn, param));
        } else if code == crate::link_state::RECORD_NOT_SET_ASIDE {
            let mut c = check(
                "hub-record-not-set-aside",
                Status::Warn,
                data_dir.join("events").display().to_string(),
            );
            c.args = vec![("reason", param)];
            out.push(c);
        } else if code == crate::link_state::RECORD_UNREADABLE {
            // This machine's own file, not the network or the hub's address.
            let mut c = check(
                "hub-record-unreadable",
                Status::Warn,
                data_dir.join(crate::hub_record::FILE).display().to_string(),
            );
            c.args = vec![("reason", param)];
            out.push(c);
        }
    }
    // t-10727: buffers the owner set aside with `agora node reset-buffer`, kept for a support look; Agora never removes them.
    for aside in crate::event_buffer::refused_set_asides(&data_dir.join("events")) {
        out.push(check(
            "event-buffer-set-aside",
            Status::Ok,
            aside.display().to_string(),
        ));
    }
    // ADR-0212: the activity records from before this machine joined another Agora, each with its size in MB (one decimal, rounded up,
    // so a small one is not "0.0"); Agora never removes them.
    for aside in crate::event_buffer::hub_set_asides(&data_dir.join("events")) {
        let bytes = std::fs::metadata(&aside).map_or(0, |m| m.len());
        let tenths = bytes.saturating_mul(10).div_ceil(1024 * 1024);
        let mut c = check(
            "activity-kept-aside",
            Status::Ok,
            aside.display().to_string(),
        );
        c.args = vec![("size", format!("{}.{}", tenths / 10, tenths % 10))];
        out.push(c);
    }

    // t-15485: the hub records of Agoras this machine has left; never read again, never removed by Agora.
    for left in crate::hub_record::left(data_dir) {
        let path = left.display().to_string();
        out.push(check("hub-record-kept-aside", Status::Ok, path));
    }

    out.push(check(
        "skip-permissions",
        Status::Ok,
        policy.skip_permissions.name(),
    ));
    // ADR-0147: the notice of waiting mesh messages is input the agent did not type.
    out.push(check(
        "mesh-tell-idle",
        Status::Ok,
        policy.tell_idle.shown(),
    ));
    // ADR-0167: whether the owner may enroll agents in Mesh standby here, and which are enrolled (as the node last wrote them).
    if !policy.mesh_standby {
        out.push(check("mesh-standby-off", Status::Ok, String::new()));
    } else {
        let enrolled = crate::mesh_standby::read_bound(data_dir);
        if enrolled.is_empty() {
            out.push(check("mesh-standby-none", Status::Ok, String::new()));
        } else {
            out.push(check("mesh-standby", Status::Ok, enrolled.join(", ")));
        }
        // ADR-0167 Amendment A: whether this machine's terminal agents are woken without a per-run enrollment.
        out.push(check(
            match policy.wake_terminal {
                crate::mesh_notice::WakeTerminal::Off => "mesh-wake-terminal-off",
                crate::mesh_notice::WakeTerminal::Leader => "mesh-wake-terminal-leader",
                crate::mesh_notice::WakeTerminal::Any => "mesh-wake-terminal-any",
            },
            Status::Ok,
            String::new(),
        ));
        // t-15546: the numbers in force.
        let mut c = check("mesh-wake-numbers", Status::Ok, String::new());
        c.args = vec![
            ("seconds", policy.wake_quiet.as_secs().to_string()),
            ("wakes", policy.wakes_per_hour.to_string()),
        ];
        out.push(c);
        // ADR-0167 Amendment D: under `leader` alone, whether an agent at work is told of the others' messages.
        if policy.wake_terminal == crate::mesh_notice::WakeTerminal::Leader {
            out.push(check(
                if policy.peer_mail {
                    "mesh-peer-mail-on"
                } else {
                    "mesh-peer-mail-off"
                },
                Status::Ok,
                String::new(),
            ));
        }
        // t-6331: the agents standing by at the end of their turn now (read from the audit file, as the budget's line is).
        let standing = crate::mesh_notice::standing(data_dir, now_ms);
        if !standing.is_empty() {
            out.push(check("mesh-stand", Status::Ok, standing.join(", ")));
        }
        // Runs whose standby wakes stopped at the hour's budget (two agents answering each other, say): nothing wakes them until it rolls.
        let held = crate::mesh_notice::over_budget(data_dir, now_ms);
        if !held.is_empty() {
            let mut c = check("mesh-standby-budget", Status::Warn, held.join(", "));
            c.args = vec![("limit", policy.wakes_per_hour.to_string())];
            out.push(c);
        }
        // ADR-0190 (the maintainer's answer 4): host-mode runs whose last wake reached no host: their mail waits, never typed.
        let unreached = crate::mesh_notice::host_unreached(data_dir, now_ms);
        if !unreached.is_empty() {
            out.push(check(
                "mesh-host-unreached",
                Status::Warn,
                unreached.join(", "),
            ));
        }
        // t-12464 (ADR-0190 Amendment D, first step): host kinds' runs started before this node was: no wake reaches them.
        let restarted = crate::mesh_standby::read_host_restarted(data_dir);
        if !restarted.is_empty() {
            out.push(check(
                "mesh-host-restarted",
                Status::Warn,
                restarted.join(", "),
            ));
        }
        // ADR-0190 slice 6: event words hosts here reported that this node does not know (a newer tool, or a misspelling): each changed
        // nothing. Shown, not a fault.
        if let Some((count, word)) = crate::mesh_notice::host_unknown_events(data_dir, now_ms) {
            let mut c = check("host-events-unknown", Status::Ok, word);
            c.args = vec![("count", count.to_string())];
            out.push(c);
        }
    }
    // ADR-0213: whether Claude Code agents here use the message tools without asking.
    out.push(check(
        if policy.unasked_tools {
            "message-tools-allowed"
        } else {
            "message-tools-ask"
        },
        Status::Ok,
        String::new(),
    ));
    // t-15546: a number for the wakes that was not taken, by its line.
    for line in policy.problems.iter().filter(|l| {
        l.split_once('=')
            .is_some_and(|(key, _)| matches!(key.trim(), "mesh.wake_quiet" | "mesh.wakes_per_hour"))
    }) {
        out.push(check(
            "mesh-wake-number-ignored",
            Status::Warn,
            line.clone(),
        ));
    }
    // t-6322 (ADR-0167 Amendment B): whether an agent whose session ended by itself is resumed for mail here, the latest one, and the
    // ones a bound holds back.
    out.push(check(
        match policy.wake_resume {
            crate::mesh_notice::WakeTerminal::Off => "mesh-wake-resume-off",
            crate::mesh_notice::WakeTerminal::Leader => "mesh-wake-resume-leader",
            crate::mesh_notice::WakeTerminal::Any => "mesh-wake-resume-any",
        },
        Status::Ok,
        String::new(),
    ));
    let resumes = crate::mesh_notice::resume_record(data_dir, now_ms);
    if let Some((id, at)) = resumes.last {
        let mut c = check("mesh-resume-last", Status::Ok, id);
        c.args = vec![("minutes", (now_ms.saturating_sub(at) / 60_000).to_string())];
        out.push(c);
    }
    if !resumes.held.is_empty() {
        out.push(check(
            "mesh-resume-held",
            Status::Warn,
            resumes.held.join(", "),
        ));
    }
    // t-2555: agents whose box still holds a counted notice an older node typed and never entered; the node never enters it, so
    // every notice after it waits until the person presses Enter there or clears the box. The running node keeps the note; with no
    // node running it may be from the last run (removed at the next start), which the sentence's "older Agora" still reads true of.
    let left = crate::notice_box::read(data_dir);
    if !left.is_empty() {
        let ids: Vec<&str> = left.iter().map(|(id, _)| id.as_str()).collect();
        out.push(check("notice-left-in-box", Status::Warn, ids.join(", ")));
    }
    let occupied = crate::mesh_notice::recent_occupied_boxes(data_dir, now_ms);
    if !occupied.is_empty() {
        out.push(check(
            "notice-box-occupied",
            Status::Warn,
            occupied.join(", "),
        ));
    }
    let narrow = crate::mesh_notice::recent_narrow_boxes(data_dir, now_ms);
    if !narrow.is_empty() {
        out.push(check("notice-box-narrow", Status::Warn, narrow.join(", ")));
    }
    if policy.show_secret {
        out.push(check("show-secret", Status::Warn, "true"));
    }
    if !policy.sandbox.is_unreadable() && !policy.problems.is_empty() {
        // Arg `lines`: where the first of them are, by number and setting, never a value.
        const MAX_SHOWN: usize = 5;
        let mut c = check(
            "policy-problems",
            Status::Warn,
            policy.problems.len().to_string(),
        );
        let parts: Vec<String> = policy
            .problem_locs
            .iter()
            .take(MAX_SHOWN)
            .map(|(ln, key)| match key {
                Some(k) => format!("{ln} {k}"),
                None => ln.to_string(),
            })
            .collect();
        let more = policy.problem_locs.len().saturating_sub(MAX_SHOWN);
        let lines = if more > 0 {
            format!("{}, +{more}", parts.join(", "))
        } else {
            parts.join(", ")
        };
        c.args.push(("lines", lines));
        out.push(c);
    }
    out
}

/// Whether a policy line the node did not understand has a key that reads as `signed_commands` misspelled: other case, `-` for `_`, a
/// missing `s` or `ed` (`signed_command`, `Signed_Commands`, `signed-commands`, `sign_commands`). The key exactly as written is
/// another warning's (`signed-commands-unparseable`).
fn misspelled_signed(line: &str) -> bool {
    let key = line
        .split(['=', ':'])
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .next()
        .unwrap_or_default();
    let folded = key.to_ascii_lowercase().replace('-', "_");
    key != "signed_commands" && folded.starts_with("sign") && folded.contains("command")
}

/// #1114: the node's data folder or manifests folder that a folder agents may read or write contains, where only the node's refusal
/// keeps them closed (Linux): the node then refuses every confined start (`protected_path_reachable`). The control socket's folder is
/// the `control-token-reachable` check's. The worktree root and the projects are not known here, so the node's own list
/// (`daemon::node_private_paths`) can hold more; it lies in the same folders in the usual layout.
fn protected_path_reachable(
    sandbox: &crate::sandbox::SandboxPolicy,
    inputs: &Inputs,
) -> Option<Check> {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut probe = sandbox.clone();
    probe.protect = vec![abs(&inputs.data_dir), abs(&inputs.manifests_dir)];
    probe.data_dir = None;
    let path = with_probe_profile(&probe, |p| {
        probe
            .protected_reachable(p)
            .map(|path| path.display().to_string())
    })??;
    Some(check("protected-path-reachable", Status::Fail, path))
}

/// The worktree the doctor's probe profiles are made for: none of the person's.
const PROBE_WORKTREE: &str = "/nonexistent-agora-doctor";

/// `check` run on the profile an agent would get under `probe`, made for [`PROBE_WORKTREE`]; `None` where agents are not confined.
/// Making a profile makes that worktree's private temp folder (`sandbox::agent_temp`), which the check sees as an agent would; it is
/// taken back once the check is done (`sandbox::TempBefore`), so the doctor leaves none behind (before, every run left one).
fn with_probe_profile<T>(
    probe: &crate::sandbox::SandboxPolicy,
    check: impl FnOnce(&agora_platform::Sandbox) -> T,
) -> Option<T> {
    let worktree = Path::new(PROBE_WORKTREE);
    let temp = crate::sandbox::TempBefore::of(worktree);
    let got = probe
        .profile("doctor", None, worktree, "")
        .map(|p| check(&p));
    temp.take_back();
    got
}

/// ADR-0083: whether this machine refuses a confined agent's connections to unix sockets it was not given (`sockets-profile` on macOS: measured on a real Mac for the agent's own socket, another one and the resolver;
/// `sockets-token` on Windows, Amendment A: measured on WHITE for the user's pipes, Docker's pipe and sockets inside and outside the
/// grants; or why not: `sockets-abstract`, `sockets-none`), which socket variables the node leaves out of an agent's environment
/// (`env-scrubbed`), which of them the owner let through (`env-passed`) and which named pipes the owner listed in `sandbox.sockets`
/// that no confinement grants (`sockets-pipes-ignored`). Names only, never values.
/// A note where the confined agents of one user share POSIX shared memory (Linux: `/dev/shm`), so one can read or replace another's
/// objects there (threat model T99): not where each gets a namespace of its own with its own `/dev/shm` (ADR-0151).
fn shm_check(namespaces: agora_platform::NamespaceSupport) -> Option<Check> {
    (agora_platform::confined_agents_share_shm()
        && namespaces != agora_platform::NamespaceSupport::Yes)
        .then(|| check("confined-shared-shm", Status::Warn, ""))
}

/// A note where confined agents are meant to have a temp folder of their own and there is no place for one the others cannot open
/// (`agora_platform::private_temp_base`): they then work in the node's own. The log says it at each start.
fn private_temp_check(found: bool) -> Option<Check> {
    (agora_platform::PRIVATE_TEMP && !found).then(|| {
        check(
            "private-temp-missing",
            Status::Warn,
            std::env::temp_dir().display().to_string(),
        )
    })
}

/// K19: a note (`shutdown-notice-missing`) when this machine does not announce a shutdown or reboot to the node (Linux with no logind on
/// the system bus, as in a container or a distribution without systemd), so the node writes its state only once it is told to stop.
/// No line where logind answers, nor off Linux (`None`).
fn shutdown_notice_check(available: Option<bool>) -> Option<Check> {
    (available == Some(false)).then(|| check("shutdown-notice-missing", Status::Warn, ""))
}

/// t-8085: a disk with less than this share of its size free is low (ten in a hundred).
const LOW_DISK_PERCENT: u128 = 10;
/// ...and so is one with less than this many bytes free (5 GiB), whatever its size.
const LOW_DISK_BYTES: u64 = 5 * 1024 * 1024 * 1024;

/// `(mount, total bytes, free bytes)` of the disk that holds `folder` (its nearest existing folder when it is not made yet), as
/// [`agora_platform::disks`] reads it; `None` where that is not read.
pub fn disk_space_of(folder: &Path) -> Option<(String, u64, u64)> {
    let mut at = folder;
    while !at.exists() {
        at = at.parent()?;
    }
    agora_platform::disks(&[at])
        .ok()?
        .into_iter()
        .find(|d| d.holds.contains(&0))
        .map(|d| (d.mount, d.total_bytes, d.free_bytes))
}

/// t-8085: one line (`disk-low`, detail: the folder) per disk that holds one of `folders` (the node's data folder, the hub's). A failure
/// where nothing more fits into the folder (`full`, a write that is tried, so it holds on every file system and without inodes or quota
/// too, t-13343). Else a note (args: `free` in GB and `percent` of the disk) under 10% or under 5 GiB free, where `space` can read the
/// disk (see [`disk_space_of`]). Two folders on one disk are one line, the full one's before the low one's.
pub fn disk_checks(
    folders: &[&Path],
    space: impl Fn(&Path) -> Option<(String, u64, u64)>,
    full: impl Fn(&Path) -> bool,
) -> Vec<Check> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let mut read: Vec<_> = folders.iter().map(|f| (f, full(f), space(f))).collect();
    read.sort_by_key(|(_, full, _)| !full);
    for (folder, full, space) in read {
        if let Some((mount, _, _)) = &space {
            if seen.contains(mount) {
                continue;
            }
            seen.push(mount.clone());
        }
        let name = folder.display().to_string();
        if full {
            out.push(check("disk-low", Status::Fail, name));
            continue;
        }
        let Some((_, total, free)) = space.filter(|(_, total, _)| *total > 0) else {
            continue;
        };
        if free < LOW_DISK_BYTES || u128::from(free) * 100 < u128::from(total) * LOW_DISK_PERCENT {
            // One decimal in GB; two under 1 GB, where one would say "0.0".
            let gb = if free < 1024 * 1024 * 1024 {
                let hundredths = u128::from(free) * 100 / (1024 * 1024 * 1024);
                format!("{}.{:02}", hundredths / 100, hundredths % 100)
            } else {
                let tenths = u128::from(free) * 10 / (1024 * 1024 * 1024);
                format!("{}.{}", tenths / 10, tenths % 10)
            };
            let percent = u128::from(free) * 100 / u128::from(total);
            let mut c = check("disk-low", Status::Warn, name);
            c.args = vec![("free", gb), ("percent", percent.to_string())];
            out.push(c);
        }
    }
    out
}

/// With less free than this, a build or a package an agent unpacks may no longer fit into the folder for temporary files. An amount and
/// not a share: that folder is often a small file system in memory, where a tenth or [`LOW_DISK_BYTES`] would warn all the time.
const LOW_TEMP_BYTES: u64 = 200 * 1024 * 1024;

/// A note (`temp-low`, detail: the folder, args: `free` in MB) when the folder for temporary files `temp` is nearly full: the programs
/// that agents run fail there while everything of Agora's goes on. None where its disk already holds one of `folders`, which
/// [`disk_checks`] looks at. `free` reads the bytes free ([`agora_platform::free_space`]).
pub fn temp_check(
    temp: &Path,
    folders: &[&Path],
    space: impl Fn(&Path) -> Option<(String, u64, u64)>,
    free: impl Fn(&Path) -> Option<u64>,
) -> Option<Check> {
    let free = free(temp).filter(|free| *free < LOW_TEMP_BYTES)?;
    if let Some((mount, _, _)) = space(temp) {
        let same = |f: &&Path| space(f).is_some_and(|(m, _, _)| m == mount);
        if folders.iter().any(same) {
            return None;
        }
    }
    let mut c = check("temp-low", Status::Warn, temp.display().to_string());
    c.args = vec![("free", (free / (1024 * 1024)).to_string())];
    Some(c)
}

/// With fewer free than this, one more agent (about eight, and three for its connection) may not start.
const FILES_OF_A_START: u64 = 16;

/// t-13471: one line (`open-files`, detail: `node`, `hub` or `keeper`; args: `open` and `limit`) per running service that has less than
/// a quarter of its open files left: a warning, and a failure where one more agent may not fit. `files` reads a process
/// ([`agora_platform::open_files_of`]).
pub fn open_files_checks(
    services: &[(&str, u32)],
    files: impl Fn(u32) -> Option<(u64, u64)>,
) -> Vec<Check> {
    let mut out = Vec::new();
    for (name, pid) in services {
        let Some((open, limit)) = files(*pid) else {
            continue;
        };
        let left = limit.saturating_sub(open);
        if left >= limit / 4 {
            continue;
        }
        let status = if left < FILES_OF_A_START {
            Status::Fail
        } else {
            Status::Warn
        };
        let mut c = check("open-files", status, *name);
        c.args = vec![("open", open.to_string()), ("limit", limit.to_string())];
        out.push(c);
    }
    out
}

/// ADR-0151 (Linux): whether confined agents get a user and mount namespace of their own here (`confined-namespaces`), or why not
/// (`confined-namespaces-off`, detail: the probe's code). No line on other systems.
fn namespaces_check(os: &str, namespaces: agora_platform::NamespaceSupport) -> Option<Check> {
    if os != "linux" {
        return None;
    }
    Some(if namespaces == agora_platform::NamespaceSupport::Yes {
        check("confined-namespaces", Status::Ok, "")
    } else {
        check("confined-namespaces-off", Status::Warn, namespaces.code())
    })
}

/// ADR-0160 Amendment A (t-6584 steps 4 and 7, Linux and macOS): whether confined terminal agents start through the holder and so keep running when
/// the local service restarts or updates (`confined-held`, `sandbox.hold = on`), or start in the service and end with it
/// (`confined-not-held`). No line on other systems.
fn hold_check(os: &str, hold: bool) -> Option<Check> {
    if !matches!(os, "linux" | "macos") {
        return None;
    }
    Some(if hold {
        check("confined-held", Status::Ok, "")
    } else {
        check("confined-not-held", Status::Ok, "")
    })
}

/// ADR-0160 Amendment A (the default-on commit): with `sandbox.hold` on, a running keeper (`running`: its pid and the link version the
/// node agreed with it) older than link version 7 answers every confined start `NotHere`, so the local service starts them and they end
/// with it until the keeper is replaced (`confined-held-old-keeper`, detail: the version, `$pid`). Nothing with no keeper running (the
/// next start runs a current one), with `sandbox.hold` off, or on other systems.
///
/// ADR-0160 Amendment B: a macOS keeper from before step 7 negotiates version 7 and answers every confined start `NotHere`, so its
/// version passes; the node noted that answer (`no_step`: that keeper's pid), and the line then names the same keeper without a version
/// (detail empty, the wording says it runs no confined start).
fn hold_keeper_check(
    os: &str,
    hold: bool,
    running: Option<(u32, u16)>,
    no_step: Option<u32>,
) -> Option<Check> {
    let (pid, version) = running?;
    if !matches!(os, "linux" | "macos") || !hold {
        return None;
    }
    if version >= crate::holder_link::LINK_VERSION_CONFINED {
        if os == "macos" && no_step == Some(pid) {
            let mut c = check("confined-held-no-step-keeper", Status::Warn, "");
            c.args.push(("pid", pid.to_string()));
            return Some(c);
        }
        return None;
    }
    let mut c = check(
        "confined-held-old-keeper",
        Status::Warn,
        version.to_string(),
    );
    c.args.push(("pid", pid.to_string()));
    Some(c)
}

/// A note when the `pwsh` a shell would start (the first `PATH` folder holding one) is a Microsoft Store App Execution Alias: it runs
/// in its package's own job, and what it starts in none, so a terminal's job, its memory and CPU limits and its end do not reach them
/// (docs/design/resource-limits.md, the Store limit; confined terminals do not start it at all). Detail: that path;
/// `$program`: `pwsh`. Never on other systems.
fn store_alias_check() -> Option<Check> {
    store_alias_in(
        &std::env::var_os("PATH")?,
        agora_platform::is_app_execution_alias,
    )
}

fn store_alias_in(paths: &std::ffi::OsStr, is_alias: impl Fn(&Path) -> bool) -> Option<Check> {
    let name = if cfg!(windows) { "pwsh.exe" } else { "pwsh" };
    let first = std::env::split_paths(paths)
        .map(|dir| dir.join(name))
        .find(|p| std::fs::symlink_metadata(p).is_ok())?;
    is_alias(&first).then(|| {
        let mut c = check("store-alias", Status::Warn, first.display().to_string());
        c.args.push(("program", "pwsh".to_string()));
        c
    })
}

fn socket_checks(sandbox: &crate::sandbox::SandboxPolicy) -> Vec<Check> {
    use agora_platform::SocketConfinement as C;
    let mut out = vec![match agora_platform::socket_confinement() {
        // Measured on a real Mac (2026-11-17): own socket open, another closed, resolver open. Other system sockets are not (the text says so).
        C::Full if std::env::consts::OS == "windows" => check("sockets-token", Status::Ok, ""),
        C::Full if std::env::consts::OS == "linux" => check("sockets-kernel", Status::Ok, ""),
        C::Full => check("sockets-profile", Status::Ok, ""),
        C::AbstractOnly => check("sockets-abstract", Status::Warn, ""),
        C::None => check("sockets-none", Status::Warn, std::env::consts::OS),
    }];
    out.push(check(
        "env-scrubbed",
        Status::Ok,
        sandbox.scrubbed_env().join(", "),
    ));
    if !sandbox.pass_env.is_empty() {
        out.push(check(
            "env-passed",
            Status::Warn,
            sandbox.pass_env.join(", "),
        ));
    }
    let pipes: Vec<String> = sandbox
        .sockets
        .iter()
        .filter(|s| agora_platform::pipe_path(s))
        .map(|s| s.display().to_string())
        .collect();
    if !pipes.is_empty() {
        out.push(check(
            "sockets-pipes-ignored",
            Status::Warn,
            pipes.join(", "),
        ));
    }
    out
}

/// How long a local service that runs may take to answer before the doctor calls it silent: one that just starts or stops takes less.
const NODE_ANSWER_WAIT: Duration = Duration::from_secs(5);

/// F518976: whether a local service runs, and answers. It answers a request (`node`, ok; a refusal is an answer too); none runs (`node`, a
/// note); or one holds the data folder (its lock) or its socket and answers nothing within `wait` (`node-not-answering`), for example with
/// its table of open files full. That is not "none runs": the advice to start one would bring a second. A connection alone says nothing:
/// the system takes it for a service that never looks at it.
fn node_check(socket: &Path, data: &Path, wait: Duration) -> Check {
    let detail = socket.display().to_string();
    let ask = v1::CommandRequest {
        request_id: "doctor".into(),
        command: Some(v1::command_request::Command::AgentList(
            v1::AgentList::default(),
        )),
        ..Default::default()
    };
    let until = Instant::now() + wait;
    loop {
        let client = if agora_platform::LOCAL_SOCKETS_SUPPORTED {
            crate::control::Client::connect_unauthenticated(socket).ok()
        } else {
            None
        };
        let connected = client.is_some();
        let left = until.saturating_duration_since(Instant::now());
        if client.is_some_and(|mut c| c.request(&ask, left.max(NODE_ASK_AT_LEAST)).is_ok()) {
            return check("node", Status::Ok, detail);
        }
        if !connected && !crate::daemon::node_holds_data(data) {
            return check("node", Status::Warn, detail);
        }
        if Instant::now() >= until {
            return check("node-not-answering", Status::Fail, detail);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The last try gets this long, however little of the wait is left.
const NODE_ASK_AT_LEAST: Duration = Duration::from_millis(200);

/// The node reads most of its policy file (`<data>/policy`: limited devices, the sandbox) only when it starts, unlike the
/// trusted-devices file, which it follows; some settings it reads at each use. With a policy file: a note that only a restart makes sure
/// of every change, and a warning when the file changed after the running node started (its socket was made then; where that cannot be
/// told, only the note). Detail: the path.
fn policy_read_at_start(policy: &Path, socket: &Path, running: bool) -> Option<Check> {
    let changed = std::fs::metadata(policy).ok()?.modified().ok()?;
    let detail = policy.display().to_string();
    let started = running
        .then(|| std::fs::metadata(socket).ok()?.modified().ok())
        .flatten();
    Some(match started {
        Some(at) if changed > at => check("policy-changed", Status::Warn, detail),
        _ => check("policy-restart", Status::Ok, detail),
    })
}

/// One note per `sandbox.read` / `sandbox.write` entry the node cannot use: dropped (`policy-path-dropped`: relative, `..`, `~` with
/// no home folder) or not there (`policy-path-missing`: skipped until it exists). Detail: `<key> = <entry as written>`. Notes, not
/// problems: agents still start, without that path. G014: a `sandbox.write` entry that reaches the user's terminals (`/dev/pts`, a folder
/// above it, or a terminal in it; [`agora_platform::reaches_terminals`]) is named too (`policy-write-terminals`): it lets every confined
/// agent read and write every other terminal of the user.
fn policy_paths(file: &Path, namespaces: agora_platform::NamespaceSupport) -> Vec<Check> {
    crate::daemon::policy_sandbox_entries(file)
        .into_iter()
        .filter_map(|(key, raw)| {
            let detail = format!("{key} = {raw}");
            match crate::sandbox::expand(&raw) {
                None => Some(check("policy-path-dropped", Status::Warn, detail)),
                Some(p) if !p.exists() => Some(check("policy-path-missing", Status::Warn, detail)),
                // ADR-0151: with a terminal space of its own, `/dev/pts` reaches only the agent's own terminals.
                Some(p)
                    if key == "sandbox.write"
                        && agora_platform::reaches_terminals(&p)
                        && namespaces != agora_platform::NamespaceSupport::Yes =>
                {
                    Some(check("policy-write-terminals", Status::Warn, detail))
                }
                Some(_) => None,
            }
        })
        .collect()
}

fn data_dir(dir: &Path) -> Check {
    check(
        "data-dir",
        if writable(dir) {
            Status::Ok
        } else {
            Status::Fail
        },
        dir.display().to_string(),
    )
}

/// Whether a file can be made and written in `dir` (made if missing). F67: a name already taken (left by an earlier run) is passed
/// over for the next one (`.doctor-<pid>`, then `.doctor-<pid>-1` to `-15`), and only a probe this run made is removed. `create_new` never follows a link planted at the probe's name.
fn writable(dir: &Path) -> bool {
    use std::io::Write;
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let pid = std::process::id();
    for n in 0..16 {
        // The first name is the one earlier versions used, so a probe one of them left behind is passed over too.
        let probe = dir.join(if n == 0 {
            format!(".doctor-{pid}")
        } else {
            format!(".doctor-{pid}-{n}")
        });
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
        {
            Ok(mut f) => {
                let written = f.write_all(b"x").is_ok();
                drop(f);
                let _ = std::fs::remove_file(&probe);
                return written;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return false,
        }
    }
    false
}

/// Every agent kind the node offers (the built-in ones and the folder's, `crate::manifests`): where it came from (`$from`: `built-in`
/// or `folder`), the program looked for (`$program`) and whether it is found (`agent-installed`), not found (`agent-missing`) or found
/// without the right to run it (`agent-broken`). The agent's own version is not shown: no manifest has a version command yet. A folder file that cannot be used is named,
/// with why: it could not be read (`manifest-invalid`), it is not an agent description in TOML (`manifest-parse`), a field of it is not
/// valid (`manifest-field`, `$field`), or it needs a newer engine than this program has (`manifest-engine`, `$required`, `$supported`);
/// its built-in kind, if any, stays. A missing folder is fine: the built-in kinds still load. The ACP registry's kinds (ADR-0092) are one
/// line, `registry-kinds` (`$detail`: how many, `$ready`: how many find their program, `$fetched`: how many of those find only a package
/// runner, which downloads the agent at its first start), not one per kind: there are dozens, most are not installed, and a missing one is not a problem. A registry kind whose program is broken or unsafe still gets its own line.
/// #1133: the owner's `agents.registry` policy is said too: `registry-off` (all switched off) or `registry-denied` (`$detail`: how many
/// the deny list switches off); a kind switched off is not counted or checked.
fn manifest_checks(
    reading: &Reading,
    home: &Path,
    registry_policy: &crate::manifests::RegistryPolicy,
    node_paths: &[PathBuf],
) -> Vec<Check> {
    let mut out = vec![check(
        "manifests",
        Status::Ok,
        reading.loaded.len().to_string(),
    )];
    let (mut registry, mut registry_ready, mut registry_fetched, mut denied) =
        (0usize, 0usize, 0usize, 0usize);
    for l in &reading.loaded {
        // By origin: a hand-made kind is never switched off by the registry policy, whatever its name.
        if l.source == crate::manifests::Source::Registry
            && registry_policy.refusal(&l.manifest.kind).is_some()
        {
            denied += 1;
            continue;
        }
        let program = crate::manifests::program(&l.manifest)
            .unwrap_or_default()
            .to_string();
        // As the node finds it (#1262): installed by agora, the PATH, then the kind's install folders.
        let found = if program.is_empty() {
            None
        } else {
            locate_with(
                home,
                &program,
                &crate::manifests::install_dirs(&l.manifest, node_paths),
            )
        };
        // Found but not runnable is "broken": the program is there and starting it would fail (ADR-0087 rung 1). Nothing is run to
        // find out, so a program that starts and then fails its own checks is not caught here.
        let broken = found.as_ref().is_some_and(|f| !runnable(f.path()));
        let installed = found.is_some() && !broken;
        let outside = found
            .is_none()
            .then(|| find_program_outside_path(&program))
            .flatten();
        // A registry kind is counted, not listed, unless its program is broken, outside PATH, or an unsafe Agora installation.
        let from_registry = l.source == crate::manifests::Source::Registry;
        if from_registry {
            registry += 1;
            registry_ready += usize::from(installed);
            registry_fetched +=
                usize::from(installed && crate::manifests::fetches_at_start(&l.manifest));
        }
        let mut c = check(
            if installed {
                "agent-installed"
            } else if broken {
                "agent-broken"
            } else if outside.is_some() {
                "agent-outside-path"
            } else {
                "agent-missing"
            },
            if installed { Status::Ok } else { Status::Warn },
            l.manifest.kind.clone(),
        );
        c.args = vec![
            ("program", program.clone()),
            ("from", l.source.name().to_string()),
        ];
        if let Some(folder) = outside {
            c.args.push(("folder", folder.to_string()));
            c.args.push(("os", std::env::consts::OS.to_string()));
        }
        // Where it was found: `agora` (installed by Agora, with the version folder) or `you` (found on the PATH or named by a path).
        if let Some(f) = &found {
            let (by, version) = match f {
                Found::Agora(_, v) => ("agora", v.clone()),
                Found::You(_) => ("you", String::new()),
            };
            c.args.push(("by", by.to_string()));
            c.args.push(("version", version));
        }
        if !from_registry || broken || outside.is_some() {
            out.push(c);
        }
        // An install folder the node does not search says so, and why: the kind may read "not installed" because of it.
        for (dir, why) in crate::manifests::refused_install_dirs(&l.manifest, node_paths) {
            let mut r = check(
                "agent-install-dir-refused",
                Status::Warn,
                l.manifest.kind.clone(),
            );
            r.args = vec![("dir", dir.display().to_string()), ("why", why.to_string())];
            out.push(r);
        }
        if !program.is_empty() && install_unsafe(home, &program) {
            let mut u = check("agent-unsafe", Status::Warn, l.manifest.kind.clone());
            u.args = vec![("program", program)];
            out.push(u);
        }
    }
    if registry > 0 {
        let mut c = check("registry-kinds", Status::Ok, registry.to_string());
        c.args = vec![
            ("ready", registry_ready.to_string()),
            ("fetched", registry_fetched.to_string()),
        ];
        out.push(c);
    }
    if registry_policy.off {
        out.push(check("registry-off", Status::Ok, ""));
    } else if denied > 0 {
        out.push(check("registry-denied", Status::Ok, denied.to_string()));
    }
    for (p, why) in reading.problems.clone() {
        use agora_adapters::manifest::ManifestError;
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.push(match why {
            crate::manifests::Problem::Read(_) => check("manifest-invalid", Status::Warn, name),
            crate::manifests::Problem::Manifest(ManifestError::Parse(_)) => {
                check("manifest-parse", Status::Warn, name)
            }
            crate::manifests::Problem::Manifest(ManifestError::Invalid { field }) => {
                let mut c = check("manifest-field", Status::Warn, name);
                c.args = vec![("field", field)];
                c
            }
            crate::manifests::Problem::Manifest(ManifestError::EngineTooOld {
                required,
                supported,
            }) => {
                let mut c = check("manifest-engine", Status::Warn, name);
                c.args = vec![
                    ("required", required.to_string()),
                    ("supported", supported.to_string()),
                ];
                c
            }
            // ADR-0117 Amendment A: the list's entry for a built-in kind is not used; the kind keeps its built-in rules.
            crate::manifests::Problem::Update { kind, error } => {
                let mut c = check("rules-list-entry", Status::Warn, kind);
                c.args = vec![("code", error.code().to_string())];
                c
            }
        });
    }
    out.extend(older_than_built_in(reading));
    // t-15503: an unchanged copy of an older shipped manifest no longer replaces the built-in one: said as information, not a fault.
    for (kind, file) in &reading.passed_over {
        let mut c = check("manifest-passed-over", Status::Ok, kind.as_str());
        c.args = vec![(
            "file",
            file.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )];
        out.push(c);
    }
    out
}

/// A manifest in the folder replaces the built-in one of its kind, so a copy made for an older release keeps replacing it after the
/// program is updated: it lacks what the newer built-in has (a session id to resume with, a skip-permissions option, the prompt
/// patterns). Found on a real machine: such copies from 11 Nov made `claude-code` agents impossible to resume. One warning for each
/// folder file whose version is older than the built-in one of the same kind, naming the file (never its path).
fn older_than_built_in(reading: &Reading) -> Vec<Check> {
    let mut out = Vec::new();
    for l in &reading.loaded {
        let crate::manifests::Source::Folder(path) = &l.source else {
            continue;
        };
        let Some(shipped) = reading.built_in.get(&l.manifest.kind) else {
            continue;
        };
        if !version_older(&l.manifest.version, &shipped.version) {
            continue;
        }
        let mut c = check("manifest-older", Status::Warn, l.manifest.kind.clone());
        c.args = vec![
            ("from", l.manifest.version.clone()),
            ("shipped", shipped.version.clone()),
            (
                "file",
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        ];
        out.push(c);
    }
    out
}

use crate::manifests::{version_older, Reading};

/// ADR-0162 (b): the login names the shipped manifest of `kind` takes on a descriptor (none for a kind not shipped).
fn shipped_fd_names(reading: &Reading, kind: &str) -> Vec<String> {
    reading
        .built_in
        .get(kind)
        .and_then(|m| m.accounts.as_ref())
        .map(|a| a.credential_fd_env.keys().cloned().collect())
        .unwrap_or_default()
}

/// ADR-0162 (b): whether some kind may get its login by descriptor here: this system passes one and a manifest the node loads
/// (`reading`) declares `[accounts] credential_fd_env`. Until then a holder of link version 3 loses nothing, so `agora doctor`
/// does not call it legacy.
pub fn descriptor_logins_in_use(reading: &Reading) -> bool {
    agora_platform::PASSES_DESCRIPTORS
        && reading.loaded.iter().any(|l| {
            l.manifest
                .accounts
                .as_ref()
                .is_some_and(|a| !a.credential_fd_env.is_empty())
        })
}

/// ADR-0093 and ADR-0137: warn about the holder's negotiated link version using the node's note. The check never contacts it.
pub fn holder_checks(home: &Path, reading: &Reading) -> Vec<Check> {
    holder_checks_with(home, descriptor_logins_in_use(reading))
}

/// [`holder_checks`] with the ADR-0162 (b) switch given: with `descriptor_logins` a holder below link version 4 is legacy too (the
/// agents it keeps get their login in their environment until it restarts). One newer than that but below link version 9 takes no report
/// token: `holder-no-tokens` (t-12464), which says what the agents it keeps lose at the node's next restart.
pub fn holder_checks_with(home: &Path, descriptor_logins: bool) -> Vec<Check> {
    use crate::holder_link::{LINK_VERSION_PASS, LINK_VERSION_PROOF, LINK_VERSION_TOKEN};

    let legacy_below = if descriptor_logins {
        LINK_VERSION_PASS
    } else {
        LINK_VERSION_PROOF
    };

    // t-15499: whether agents that start from now on get a holder of this version (the wording says what to do about the old one).
    let beside = if crate::holder::room_beside(home) {
        "yes"
    } else {
        "no"
    };
    let mut checks = Vec::new();
    for holder in crate::holder_note::running_holders(home) {
        // t-6783: a holder of link version 1 or 2 is refused (the node's note names it). It and its agents run on, unseen, until
        // `agora down --agents` or a reboot.
        if let Some(refused) = holder.as_refused(home) {
            // The detail is the count of agents it keeps (a number, for the sentence's plural).
            let mut c = check("holder-refused", Status::Warn, refused.kept.to_string());
            c.args.push(("pid", refused.pid.to_string()));
            c.args.push(("version", refused.version.to_string()));
            c.args.push(("beside", beside.to_string()));
            checks.push(c);
            continue;
        }
        if !agora_platform::HOLDER_PROOF_REQUIRED && holder.version < legacy_below {
            let mut legacy = check(
                "holder-link-legacy",
                Status::Warn,
                holder.version.to_string(),
            );
            legacy.args.push(("pid", holder.pid.to_string()));
            legacy.args.push(("beside", beside.to_string()));
            checks.push(legacy);
        } else if holder.version < LINK_VERSION_TOKEN {
            let mut old = check("holder-no-tokens", Status::Warn, holder.version.to_string());
            old.args.push(("pid", holder.pid.to_string()));
            old.args.push(("beside", beside.to_string()));
            checks.push(old);
        }
    }
    checks
}

/// t-12464: under a keeper that is too old ([`holder_checks`] named it), starting an agent again helps only until the node's next restart,
/// so `mesh-host-restarted` becomes `mesh-host-restarted-keeper`, whose sentence says so. Not where a new start gets a keeper of this
/// version beside the old one (t-15499): there it does last.
pub fn say_keeper_first(checks: &mut [Check]) {
    if !checks.iter().any(|c| {
        matches!(c.id, "holder-no-tokens" | "holder-link-legacy")
            && c.args.contains(&("beside", "no".to_string()))
    }) {
        return;
    }
    for c in checks {
        if c.id == "mesh-host-restarted" {
            c.id = "mesh-host-restarted-keeper";
        }
    }
}

/// t-3228 follow-up: `node-project-missing` (detail: the folder) for each of the node's own projects that is not a git checkout it can
/// open (moved, deleted, its `.git` gone, no commit yet, or Git does not answer). The node starts without it, and no agent
/// starts there, so a warning, never a failure. Read only: the same check the node makes at its start.
pub fn project_checks(projects: &[PathBuf]) -> Vec<Check> {
    projects
        .iter()
        .zip(crate::git::discover_checkouts(projects))
        .filter(|(_, found)| found.is_err())
        .map(|(p, _)| {
            check(
                "node-project-missing",
                Status::Warn,
                p.display().to_string(),
            )
        })
        .collect()
}

/// The folder agents' copies of the person's projects go in (`worktree_root`): `worktrees-open` (detail: the folder)
/// when another user of this machine can enter it. A start closes it where it can, and where it cannot (another owner on Windows) it
/// says so only in the node's log, so the person hears it here. `worktrees-unchecked` when its access cannot be read: no answer is no
/// all-clear. Nothing when it is missing (the first start makes it closed) or closed. A warning, never a failure: agents run either way.
/// Read only: nothing is made or changed.
pub fn worktree_folder_checks(root: &Path) -> Vec<Check> {
    match agora_platform::folder_access(root) {
        Ok(agora_platform::FolderAccess::OpenToOthers) => {
            let mut c = check("worktrees-open", Status::Warn, root.display().to_string());
            // What to do differs by system; the sentence names only this one's way.
            c.args.push(("os", std::env::consts::OS.to_string()));
            vec![c]
        }
        Ok(agora_platform::FolderAccess::OwnerOnly | agora_platform::FolderAccess::Missing) => {
            Vec::new()
        }
        Err(_) => vec![check(
            "worktrees-unchecked",
            Status::Warn,
            root.display().to_string(),
        )],
    }
}

/// How many days before the kept first-party agent list runs out `agora doctor` warns (ADR-0142 Amendment B): a release brings a
/// newer list long before, so a warning means this machine has not been updated for months.
pub const AGENT_LIST_WARN_DAYS: u64 = 30;

/// ADR-0142 Amendment B: the first-party agent list kept on this machine, when the owner keeps no list of their own (theirs is the
/// source then, and this one is not used). Read only: the list is checked as an install checks it, under the pinned release key and
/// against its record, and nothing is written. `agent-list` with the days left; a warning under [`AGENT_LIST_WARN_DAYS`], when it
/// ran out, when its record is ahead of it or cannot be read (`agent-list-record`, with the record's path, so the owner can start
/// again), or when it does not open (its detail word). Never a failure: running agents do not depend on it.
pub fn agent_list_checks(home: &Path, now_ms: u64) -> Vec<Check> {
    use agora_adapters::agent_install as inst;
    if std::fs::symlink_metadata(inst::source_path(home)).is_ok()
        || std::fs::symlink_metadata(inst::first_party_path(home)).is_err()
    {
        return Vec::new();
    }
    let Some(key) = crate::agent_installs::release_key(home) else {
        return vec![check("agent-list-refused", Status::Warn, "release_key")];
    };
    const DAY_MS: u64 = 24 * 60 * 60 * 1000;
    vec![match inst::peek_first_party(home, &key, now_ms) {
        Ok(list) => {
            let days = list.expires_ms.saturating_sub(now_ms) / DAY_MS;
            if days < AGENT_LIST_WARN_DAYS {
                check("agent-list-expiring", Status::Warn, days.to_string())
            } else {
                check("agent-list", Status::Ok, days.to_string())
            }
        }
        Err(e) if e.detail == "expired" => check("agent-list-expired", Status::Warn, ""),
        // The record is ahead of the kept list or cannot be read: say where it is and how to start again.
        Err(e) if e.detail == "rollback" || e.detail == inst::LIST_STATE_UNREADABLE => {
            let mut c = check("agent-list-record", Status::Warn, e.detail);
            c.args = vec![(
                "path",
                inst::first_party_state_path(home).display().to_string(),
            )];
            c
        }
        Err(e) => check("agent-list-refused", Status::Warn, e.detail),
    }]
}

/// ADR-0117 Amendment A: the signed detection-rule list as the node uses it (`kept`, from [`crate::manifests::rule_updates::kept`]), only when
/// the owner's `manifests.updates` is on. `rules-list` with the days left; `rules-list-none` when none is kept yet; a warning when it
/// ran out (`rules-list-expired`), when its record is ahead of it or cannot be read (`rules-list-record`, with the record's path), or
/// when it does not open (`rules-list-refused`, its detail word). Never a failure: the built-in rules stay in force.
pub fn rule_list_checks(
    kept: &crate::manifests::rule_updates::Kept,
    home: &Path,
    now_ms: u64,
) -> Vec<Check> {
    use crate::manifests::rule_updates::Kept;
    use agora_adapters::agent_install as inst;
    const DAY_MS: u64 = 24 * 60 * 60 * 1000;
    match kept {
        Kept::Off => Vec::new(),
        Kept::NoList => vec![check("rules-list-none", Status::Ok, "")],
        Kept::List(list) => vec![check(
            "rules-list",
            Status::Ok,
            (list.expires_ms.saturating_sub(now_ms) / DAY_MS).to_string(),
        )],
        Kept::Refused(e) if e.detail == "expired" => {
            vec![check("rules-list-expired", Status::Warn, "")]
        }
        Kept::Refused(e) if e.detail == "rollback" || e.detail == inst::LIST_STATE_UNREADABLE => {
            let mut c = check("rules-list-record", Status::Warn, e.detail.clone());
            c.args = vec![(
                "path",
                inst::rules_list_state_path(home).display().to_string(),
            )];
            vec![c]
        }
        Kept::Refused(e) => vec![check("rules-list-refused", Status::Warn, e.detail.clone())],
    }
}

/// True when nothing failed (warnings are fine): the exit status of `agora doctor`.
pub fn healthy(checks: &[Check]) -> bool {
    checks.iter().all(|c| c.status != Status::Fail)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The manifest checks over a reading of their own.
    fn manifests(
        dir: &Path,
        home: &Path,
        registry_policy: &crate::manifests::RegistryPolicy,
        node_paths: &[PathBuf],
        rules: Option<&agora_adapters::rules_update::RulesList>,
    ) -> Vec<Check> {
        let reading = crate::manifests::read_all(dir, rules);
        manifest_checks(&reading, home, registry_policy, node_paths)
    }

    /// The credential checks over a reading of their own.
    fn credential_checks(
        dir: &Path,
        store: &crate::credentials::SecretStore,
        policy: &crate::daemon::Policy,
        confined: bool,
        env: impl Fn(&str) -> Option<String>,
    ) -> Vec<Check> {
        let reading = crate::manifests::read_all(dir, None);
        credential_checks_of(&reading, store, policy, confined, env)
    }

    /// F518976: a service that holds the data folder runs, whether it takes a connection or not; one that starts gets its moment.
    #[test]
    fn a_silent_service_is_not_called_absent() {
        let home = std::env::temp_dir().join(format!("agora-doc-silent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (socket, data) = (home.join("node.sock"), home.join("data"));
        std::fs::create_dir_all(&data).unwrap();
        let said = |wait| {
            let c = node_check(&socket, &data, Duration::from_millis(wait));
            (c.id, c.status)
        };
        let begun = Instant::now();
        assert_eq!(said(60_000), ("node", Status::Warn));
        assert!(begun.elapsed() < Duration::from_secs(30), "waited for none");
        let lock =
            agora_platform::open_lock_private(&data.join(crate::daemon::HOME_LOCK_FILE)).unwrap();
        lock.try_lock().unwrap();
        assert_eq!(said(0), ("node-not-answering", Status::Fail));
        // A connection that nobody looks at is no answer; a service that was only starting answers a moment later.
        #[cfg(unix)]
        {
            use crate::control::KIND_RESPONSE;
            use agora_protocol::{Decoder, Frame};
            use prost::Message;
            use std::io::{Read, Write};
            let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
            assert_eq!(said(300), ("node-not-answering", Status::Fail));
            let answers = std::thread::spawn(move || loop {
                let (mut peer, _) = listener.accept().unwrap();
                let (mut decoder, mut buf) = (Decoder::new(1 << 20), [0; 4096]);
                let asked = loop {
                    match peer.read(&mut buf) {
                        Ok(0) | Err(_) => break None,
                        Ok(n) => decoder.push(&buf[..n]),
                    }
                    if let Some(frame) = decoder.next_frame().unwrap() {
                        break Some(frame);
                    }
                };
                let Some(asked) = asked else { continue };
                let request = v1::CommandRequest::decode(asked.payload.as_slice()).unwrap();
                let answer = v1::CommandResponse {
                    request_id: request.request_id,
                    result: Some(v1::command_response::Result::Err(v1::ErrorInfo::default())),
                };
                let frame = Frame {
                    stream_id: asked.stream_id,
                    kind: KIND_RESPONSE,
                    seq: None,
                    payload: answer.encode_to_vec(),
                };
                // The connections given up before are still in the queue; writing to them fails.
                if peer.write_all(&frame.encode(1 << 20).unwrap()).is_ok()
                    && peer.read(&mut buf).is_ok_and(|n| n == 0)
                {
                    return;
                }
            });
            assert_eq!(said(60_000), ("node", Status::Ok));
            drop(answers);
        }
        drop(lock);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_program_outside_path_reports_the_first_fixed_folder_only() {
        let home = tmp("outside-path");
        let first = home.join("first");
        let second = home.join("second");
        let program = "fixture.exe";
        for dir in [&first, &second] {
            std::fs::create_dir(dir).unwrap();
            let file = dir.join(program);
            std::fs::write(&file, []).unwrap();
            agora_platform::set_executable(&file, true).unwrap();
        }
        let folders = ["~/first", "~/second"];
        let find = |name, path: &[&Path]| {
            let path = std::env::join_paths(path).unwrap();
            find_program_outside_path_in(name, Some(&home), &path, &folders)
        };
        assert_eq!(find(program, &[]), Some("~/first"));
        assert_eq!(find(program, &[&first]), Some("~/second"));
        assert_eq!(find(program, &[&first, &second]), None);
        assert_eq!(find("../first/fixture.exe", &[]), None);
        assert_eq!(find("not-here.exe", &[]), None);
        if agora_platform::SHELL_SCRIPTS_RUN {
            agora_platform::set_executable(&first.join(program), false).unwrap();
            assert_eq!(find(program, &[]), Some("~/second"));
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// ADR-0172 decision 5: the policy's value when it is off, and one line per gh binding, warned when it cannot read now.
    #[test]
    fn doctor_names_each_gh_binding_and_why_it_cannot_read() {
        let d = std::env::temp_dir().join(format!("agora-doctor-gh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(gh_read_checks(&d, false, true).is_empty());
        std::fs::write(
            d.join("github.toml"),
            "[[gh_bindings]]\nproject_id = \"id:p\"\nrepository_id = 14\n",
        )
        .unwrap();
        let line = |off, found| {
            gh_read_checks(&d, off, found)
                .into_iter()
                .map(|c| (c.id, c.status, c.detail, c.args))
                .collect::<Vec<_>>()
        };
        let args = vec![("repository_id", "14".to_string())];
        assert_eq!(
            line(false, true),
            [(
                "github-gh-binding",
                Status::Ok,
                "id:p".to_string(),
                args.clone()
            )]
        );
        assert_eq!(
            line(false, false),
            [(
                "github-gh-binding-no-gh",
                Status::Warn,
                "id:p".to_string(),
                args.clone()
            )]
        );
        let off = line(true, true);
        assert_eq!(off.len(), 2);
        assert_eq!(off[0].0, "github-gh-read-off");
        assert_eq!(
            off[1],
            (
                "github-gh-binding-off",
                Status::Warn,
                "id:p".to_string(),
                args
            )
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// F2451's review: a program just written is "busy" while a child some other thread forked before the file was closed has not
    /// exec'd yet. Here that child waits 1.5 s before exec, longer than the old 1 s of retries: the program is run once it is free,
    /// within the limit. It holds a copy of every descriptor of the test process meanwhile, so the case runs alone in a process of its
    /// own (this test binary again, with only it selected).
    #[cfg(unix)]
    #[test]
    fn a_busy_program_is_run_once_it_is_free_within_the_limit() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "doctor::tests::busy_program_alone",
                "--test-threads",
                "1",
                "--nocapture",
            ])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && text.contains("1 passed"), "{text}");
    }

    /// The case of [`a_busy_program_is_run_once_it_is_free_within_the_limit`], run by it in a process of its own.
    #[cfg(unix)]
    #[test]
    #[ignore = "run alone by a_busy_program_is_run_once_it_is_free_within_the_limit"]
    fn busy_program_alone() {
        let dir = std::env::temp_dir().join(format!("agora-busy-doctor-{}", std::process::id()));
        let (program, sibling) = busy_program(&dir, b"#!/bin/sh\necho 'Agora 9.9.9'\n");
        let (status, out) = output_within(
            std::process::Command::new(&program),
            std::time::Duration::from_secs(5),
            64,
        )
        .unwrap();
        assert!(status.success());
        assert_eq!(String::from_utf8_lossy(&out).trim(), "Agora 9.9.9");
        sibling.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F2417: the time a busy program was retried counts against the caller's limit, for its output too. The program is busy for
    /// 1.5 s and then keeps its output open: with a limit of 2 s the call ends at about 2 s, not 1.5 s more than that. Run alone,
    /// as [`a_busy_program_is_run_once_it_is_free_within_the_limit`] is.
    #[cfg(unix)]
    #[test]
    fn a_busy_wait_counts_against_the_limit_for_the_output_too() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "doctor::tests::busy_wait_limit_alone",
                "--test-threads",
                "1",
                "--nocapture",
            ])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && text.contains("1 passed"), "{text}");
    }

    /// The case of [`a_busy_wait_counts_against_the_limit_for_the_output_too`], run by it in a process of its own.
    #[cfg(unix)]
    #[test]
    #[ignore = "run alone by a_busy_wait_counts_against_the_limit_for_the_output_too"]
    fn busy_wait_limit_alone() {
        let dir = std::env::temp_dir().join(format!("agora-busy-limit-{}", std::process::id()));
        let (program, sibling) = busy_program(&dir, b"#!/bin/sh\nsleep 6\necho late\n");
        let limit = std::time::Duration::from_secs(2);
        let started = std::time::Instant::now();
        let ended = output_within(std::process::Command::new(&program), limit, 64);
        let took = started.elapsed();
        sibling.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(ended, Err(Missed::OutputOpen)), "{ended:?}");
        assert!(
            took < limit + std::time::Duration::from_millis(600),
            "ended after {took:?}, limit {limit:?}"
        );
    }

    /// A program written at `dir/program` while another thread forks; that thread's child waits 1.5 s before exec, so the program is
    /// "busy" (ETXTBSY) for that long. Returns the program and the thread, to be joined.
    #[cfg(unix)]
    fn busy_program(
        dir: &std::path::Path,
        script: &[u8],
    ) -> (std::path::PathBuf, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        use std::os::unix::process::CommandExt;
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        let program = dir.join("program");
        let mut file = std::fs::File::create(&program).unwrap();
        file.write_all(script).unwrap();
        // While the file is open for writing, another thread forks; its child says so, then waits 1.5 s before exec.
        let (mut forked, mut tell) = std::io::pipe().unwrap();
        let sibling = std::thread::spawn(move || {
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.args(["-c", "exit 0"]);
            // SAFETY: between fork and exec the child only writes one byte to a pipe and sleeps.
            unsafe {
                cmd.pre_exec(move || {
                    let _ = tell.write(b"f");
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    Ok(())
                });
            }
            let _ = cmd.status();
        });
        let mut byte = [0u8; 1];
        forked.read_exact(&mut byte).unwrap();
        drop(file);
        agora_platform::set_executable(&program, true).unwrap();
        (program, sibling)
    }

    /// ADR-0151: where confined agents share POSIX shared memory (no namespaces of their own), the doctor says so, as a note; where
    /// each gets its own /dev/shm it says that instead. The namespaces line names why not, on Linux only.
    /// ADR-0160 Amendment A (t-6584 step 4): on Linux the doctor says which way confined agents start (through the holder with
    /// `sandbox.hold = on`, else in the local service); no line elsewhere.
    #[test]
    fn the_doctor_says_whether_confined_agents_start_through_the_holder() {
        let on = hold_check("linux", true).unwrap();
        assert_eq!((on.id, on.status), ("confined-held", Status::Ok));
        let off = hold_check("linux", false).unwrap();
        assert_eq!((off.id, off.status), ("confined-not-held", Status::Ok));
        assert!(hold_check("macos", true).is_some());
        assert!(hold_check("windows", false).is_none());
    }

    /// The default-on commit: a keeper from before link version 7 still running is named while the policy holds confined agents,
    /// since they start in the local service until it is replaced; a current keeper, none, `sandbox.hold = off` or Windows: no line.
    #[test]
    fn the_doctor_names_a_keeper_too_old_to_hold_confined_agents() {
        use crate::holder_link::LINK_VERSION_CONFINED as V7;
        let old = hold_keeper_check("linux", true, Some((42, V7 - 1)), None).unwrap();
        assert_eq!(
            (old.id, old.status),
            ("confined-held-old-keeper", Status::Warn)
        );
        assert_eq!(old.detail, (V7 - 1).to_string());
        assert!(old.args.contains(&("pid", "42".to_string())));
        assert!(hold_keeper_check("macos", true, Some((42, 3)), None).is_some());
        assert!(hold_keeper_check("linux", true, Some((42, V7)), None).is_none());
        assert!(hold_keeper_check("linux", true, Some((42, V7 + 1)), None).is_none());
        assert!(hold_keeper_check("linux", true, None, None).is_none());
        assert!(hold_keeper_check("linux", false, Some((42, 3)), None).is_none());
        assert!(hold_keeper_check("windows", true, Some((42, 3)), None).is_none());
    }

    /// ADR-0160 Amendment B: a macOS keeper that passes the version check but answered a confined start `NotHere` is named, on macOS only.
    #[test]
    fn the_doctor_names_a_mac_keeper_that_runs_no_confined_start() {
        use crate::holder_link::LINK_VERSION_CONFINED as V7;
        let c = hold_keeper_check("macos", true, Some((42, V7)), Some(42)).unwrap();
        assert_eq!(
            (c.id, c.status),
            ("confined-held-no-step-keeper", Status::Warn)
        );
        assert!(c.args.contains(&("pid", "42".to_string())));
        assert!(hold_keeper_check("macos", true, Some((42, V7)), Some(7)).is_none());
        assert!(hold_keeper_check("macos", true, Some((42, V7)), None).is_none());
        assert!(hold_keeper_check("macos", false, Some((42, V7)), Some(42)).is_none());
        assert!(hold_keeper_check("linux", true, Some((42, V7)), Some(42)).is_none());
    }

    #[test]
    fn the_owner_is_told_when_confined_agents_have_no_private_temp_folder() {
        assert!(private_temp_check(true).is_none());
        let c = private_temp_check(false);
        assert_eq!(c.is_some(), agora_platform::PRIVATE_TEMP);
        if let Some(c) = c {
            assert_eq!((c.id, c.status), ("private-temp-missing", Status::Warn));
        }
    }

    #[test]
    fn confined_agents_are_told_whether_they_share_posix_shared_memory() {
        use agora_platform::NamespaceSupport as N;
        assert_eq!(
            agora_platform::confined_agents_share_shm(),
            agora_platform::SANDBOX_DEVICE_WRITES.contains(&"/dev/shm")
        );
        assert!(shm_check(N::Yes).is_none(), "each has its own /dev/shm");
        for off in [
            N::UsernsRestricted,
            N::UsernsDisabled,
            N::MaxUserNamespaces,
            N::MountRefused,
            N::Unavailable,
        ] {
            let c = shm_check(off);
            assert_eq!(c.is_some(), agora_platform::confined_agents_share_shm());
            if let Some(c) = c {
                assert_eq!((c.id, c.status), ("confined-shared-shm", Status::Warn));
            }
            let n = namespaces_check("linux", off).unwrap();
            assert_eq!(
                (n.id, n.status, n.detail.as_str()),
                ("confined-namespaces-off", Status::Warn, off.code())
            );
        }
        let yes = namespaces_check("linux", N::Yes).unwrap();
        assert_eq!((yes.id, yes.status), ("confined-namespaces", Status::Ok));
        assert!(namespaces_check("macos", N::Unavailable).is_none());
        // K19: the shutdown note only where Linux has no logind; none where it answers or off Linux.
        let missing = shutdown_notice_check(Some(false)).unwrap();
        assert_eq!(
            (missing.id, missing.status),
            ("shutdown-notice-missing", Status::Warn)
        );
        assert!(shutdown_notice_check(Some(true)).is_none());
        assert!(shutdown_notice_check(None).is_none());
        assert!(namespaces_check("windows", N::Unavailable).is_none());
    }

    /// docs/design/resource-limits.md (the Store limit): the doctor names the `pwsh` a shell would start when that one is a Store
    /// alias, as a note; a later alias behind a plain `pwsh`, or no `pwsh` at all, says nothing.
    #[test]
    fn a_store_alias_first_on_the_path_is_a_note() {
        let root = std::env::temp_dir().join(format!("agora-doctor-alias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (empty, plain, alias) = (root.join("empty"), root.join("plain"), root.join("alias"));
        let name = if cfg!(windows) { "pwsh.exe" } else { "pwsh" };
        for d in [&empty, &plain, &alias] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(plain.join(name), "x").unwrap();
        std::fs::write(alias.join(name), "x").unwrap();
        let is_alias = |p: &Path| p.starts_with(&alias);
        let path = |dirs: &[&PathBuf]| std::env::join_paths(dirs).unwrap();

        let c = store_alias_in(&path(&[&empty, &alias, &plain]), is_alias).expect("a note");
        assert_eq!((c.id, c.status), ("store-alias", Status::Warn));
        assert_eq!(c.detail, alias.join(name).display().to_string());
        assert_eq!(c.args, vec![("program", "pwsh".to_string())]);
        assert_eq!(store_alias_in(&path(&[&plain, &alias]), is_alias), None);
        assert_eq!(store_alias_in(&path(&[&empty]), is_alias), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A home with no installed agents.
    fn none_home() -> PathBuf {
        std::env::temp_dir().join("agora-doctor-no-such-home")
    }

    /// What `agora agent install` leaves for `exe`, made by hand.
    fn installed_layout(home: &Path, version: &str, exe: &str) {
        let agents = home.join("agents");
        let vdir = agents.join("fake").join(version);
        std::fs::create_dir_all(&vdir).unwrap();
        std::fs::create_dir_all(agents.join("bin")).unwrap();
        std::fs::write(vdir.join(exe), "x").unwrap();
        for d in [&agents, &agents.join("bin"), &agents.join("fake"), &vdir] {
            agora_platform::restrict_to_owner(d).unwrap();
        }
        agora_platform::set_executable(&vdir.join(exe), true).unwrap();
        std::fs::write(agents.join("fake").join("current"), version).unwrap();
        std::fs::write(agents.join("fake").join("exe"), exe).unwrap();
        let relative = Path::new("..").join("fake").join(version).join(exe);
        agora_platform::install_launcher(&vdir.join(exe), &relative, &agents.join("bin").join(exe))
            .unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-doctor-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn run_fixture(inputs: &Inputs) -> Vec<Check> {
        let root = inputs
            .manifests_dir
            .parent()
            .expect("test manifests parent");
        crate::supervisor::fake_agent_bin::hide_installed_host(root, &inputs.manifests_dir);
        run(inputs)
    }

    fn find<'a>(c: &'a [Check], id: &str) -> Vec<&'a Check> {
        c.iter().filter(|c| c.id == id).collect()
    }

    #[test]
    fn a_data_folder_inside_a_folder_agents_may_read_is_named_where_only_a_refusal_closes_it() {
        let d = std::fs::canonicalize(tmp("protected")).unwrap();
        let inputs = Inputs {
            data_dir: d.join("node/data"),
            socket: d.join("sock/node.sock"),
            manifests_dir: d.join("sock/manifests"),
            agora_home: none_home(),
        };
        std::fs::create_dir_all(&inputs.data_dir).unwrap();
        let mut policy = crate::sandbox::SandboxPolicy {
            level: crate::sandbox::Level::Worktree,
            ..Default::default()
        };
        // Nothing the agents are given reaches the node's folders (unless the system temp folder is one agents are given: `/tmp` on
        // Linux, where `TMPDIR` is not set).
        let given = with_probe_profile(&policy, |p| policy.path_reachable(&d, p)).unwrap_or(false);
        if !given {
            assert!(protected_path_reachable(&policy, &inputs).is_none());
        }
        // The owner gives every agent the folder holding the data folder.
        policy.read = vec![d.join("node")];
        let c = protected_path_reachable(&policy, &inputs);
        if agora_platform::PROTECTED_PATHS_BY_REFUSAL {
            let c = c.expect("named");
            assert_eq!((c.id, c.status), ("protected-path-reachable", Status::Fail));
            assert_eq!(c.detail, inputs.data_dir.display().to_string());
        } else {
            assert!(c.is_none());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    const MANIFEST: &str = "kind = \"demo\"\ndisplay_name = \"Demo\"\nversion = \"1\"\nmin_engine = 1\n[process]\nnames = [\"demo\"]\nlaunch = [\"LAUNCH\"]\n";

    #[test]
    fn healthy_machine_with_no_node_running() {
        let d = tmp("healthy");
        let checks = run_fixture(&Inputs {
            data_dir: d.join("data"),
            socket: d.join("nope.sock"),
            manifests_dir: d.join("manifests"),
            agora_home: none_home(),
        });
        assert_eq!(find(&checks, "version")[0].status, Status::Ok);
        assert_eq!(find(&checks, "data-dir")[0].status, Status::Ok);
        assert_eq!(find(&checks, "node")[0].status, Status::Warn);
        // #1150: no runner folder left in part, no line about them; two left, counted.
        assert!(find(&checks, "runner-folders-left").is_empty());
        for n in [
            "agent-1.0011223344556677.left",
            "agent-2.8899aabbccddeeff.left",
            "agent-3.0123456789abcdef",
        ] {
            std::fs::create_dir_all(d.join("data/runner").join(n)).unwrap();
        }
        let again = run_fixture(&Inputs {
            data_dir: d.join("data"),
            socket: d.join("nope.sock"),
            manifests_dir: d.join("manifests"),
            agora_home: none_home(),
        });
        let left = find(&again, "runner-folders-left");
        assert_eq!(
            (left[0].status, left[0].detail.as_str()),
            (Status::Warn, "2")
        );
        // t-6454: cards the board set aside, counted with where they are; a file that cannot be read is said too, never a silent zero.
        assert!(find(&checks, "board-rows-aside").is_empty());
        assert!(find(&checks, "board-rows-aside-unreadable").is_empty());
        let kept = d.join("data").join(crate::mesh_server::rows_aside::FILE);
        let row = r#"{"at_ms":1,"revision":2,"reason":"entry","row":{"id":"t-1"}}"#;
        std::fs::write(&kept, format!(r#"{{"version":1,"rows":[{row},{row}]}}"#)).unwrap();
        let aside = board_rows_aside(&d.join("data")).unwrap();
        assert_eq!(
            (aside.id, aside.status, aside.detail.as_str()),
            ("board-rows-aside", Status::Warn, "2")
        );
        assert_eq!(aside.args, [("path", kept.display().to_string())]);
        std::fs::write(&kept, "not the file").unwrap();
        let unreadable = board_rows_aside(&d.join("data")).unwrap();
        assert_eq!(
            (unreadable.id, unreadable.status, unreadable.detail),
            (
                "board-rows-aside-unreadable",
                Status::Warn,
                kept.display().to_string()
            )
        );
        std::fs::write(&kept, r#"{"version":1,"rows":[]}"#).unwrap();
        assert!(board_rows_aside(&d.join("data")).is_none());
        // t-6599: from three quarters of its limit, the file is said to be near full, with how full; below that, nothing.
        let limit = crate::mesh_server::rows_aside::LIMIT;
        assert!(board_rows_aside_near_full(&d.join("data")).is_none());
        let at = |len: u64| {
            std::fs::File::create(&kept).unwrap().set_len(len).unwrap();
            board_rows_aside_near_full(&d.join("data")).map(|c| (c.id, c.status, c.detail, c.args))
        };
        assert_eq!(at(limit * 3 / 4 - 1), None);
        let path = vec![("path", kept.display().to_string())];
        assert_eq!(
            at(limit * 3 / 4),
            Some((
                "board-rows-aside-near-full",
                Status::Warn,
                "75".to_owned(),
                path.clone()
            ))
        );
        assert_eq!(
            at(limit),
            Some((
                "board-rows-aside-near-full",
                Status::Warn,
                "100".to_owned(),
                path
            ))
        );
        std::fs::remove_file(&kept).unwrap();
        assert!(board_rows_aside_near_full(&d.join("data")).is_none());
        // No manifests folder: the built-in kinds still load.
        assert_eq!(find(&checks, "manifests")[0].status, Status::Ok);
        assert_eq!(
            find(&checks, "manifests")[0].detail,
            crate::manifests::load(Path::new("")).0.len().to_string()
        );
        // #1133: the owner's policy switches them off, all or some; doctor says so and counts what is left.
        let off = crate::manifests::RegistryPolicy {
            off: true,
            ..Default::default()
        };
        let checks_off = manifests(&d.join("manifests"), &none_home(), &off, &[], None);
        assert_eq!(find(&checks_off, "registry-off").len(), 1);
        assert!(find(&checks_off, "registry-kinds").is_empty());
        let deny = crate::manifests::RegistryPolicy {
            off: false,
            deny: ["registry-gemini".to_string(), "registry-goose".to_string()].into(),
        };
        let checks_deny = manifests(&d.join("manifests"), &none_home(), &deny, &[], None);
        assert_eq!(find(&checks_deny, "registry-denied")[0].detail, "2");
        assert_eq!(
            find(&checks_deny, "registry-kinds")[0]
                .detail
                .parse::<usize>()
                .unwrap()
                + 2,
            find(&checks, "registry-kinds")[0]
                .detail
                .parse::<usize>()
                .unwrap()
        );
        // The registry's kinds are one line, not a warning per kind that is not installed.
        let registry = find(&checks, "registry-kinds");
        assert_eq!(registry.len(), 1);
        assert_eq!(registry[0].status, Status::Ok);
        assert!(registry[0].detail.parse::<usize>().unwrap() >= 40);
        // F519302: those that only find a package runner are counted apart, never more than those that find a program.
        let count = |name| {
            let (_, v) = registry[0].args.iter().find(|(k, _)| *k == name).unwrap();
            v.parse::<usize>().unwrap()
        };
        assert!(count("fetched") <= count("ready"));
        assert_eq!(count("fetched") > 0, on_path("npx") || on_path("uvx"));
        assert!(!checks
            .iter()
            .any(|c| c.detail.starts_with(crate::manifests::REGISTRY_PREFIX)));
        // Where terminals are unsupported (Windows for now) that is a reported problem, not a healthy machine.
        let git_ok = find(&checks, "git")[0].status == Status::Ok;
        assert_eq!(healthy(&checks), git_ok && agora_platform::PTY_SUPPORTED);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_policy_file_is_said_to_need_a_restart_and_a_change_after_the_start_is_a_warning() {
        let d = tmp("policy-restart");
        let policy = d.join("policy");
        let socket = d.join("node.sock");
        let at = |p: &Path, t: std::time::SystemTime| {
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        };
        let now = std::time::SystemTime::now();
        let minute = std::time::Duration::from_secs(60);
        // No policy file: nothing to say.
        assert!(policy_read_at_start(&policy, &socket, true).is_none());
        std::fs::write(&policy, "device.web-1.projects = shop\n").unwrap();
        std::fs::write(&socket, "").unwrap();
        // No node running, or one started after the last change: the note.
        for running in [false, true] {
            at(&socket, now);
            at(&policy, now - minute);
            let c = policy_read_at_start(&policy, &socket, running).unwrap();
            assert_eq!((c.id, c.status), ("policy-restart", Status::Ok));
            assert_eq!(c.detail, policy.display().to_string());
        }
        // Changed after the running node started: the warning, which is a note and not a problem.
        at(&socket, now - minute);
        at(&policy, now);
        let c = policy_read_at_start(&policy, &socket, true).unwrap();
        assert_eq!((c.id, c.status), ("policy-changed", Status::Warn));
        assert!(healthy(&[c]));
        // Where the start cannot be told (no socket file, e.g. a named pipe), only the note.
        std::fs::remove_file(&socket).unwrap();
        assert_eq!(
            policy_read_at_start(&policy, &socket, true).unwrap().id,
            "policy-restart"
        );
        // `run` says it too.
        let checks = run_fixture(&Inputs {
            data_dir: d.clone(),
            socket: d.join("nope.sock"),
            manifests_dir: d.join("manifests"),
            agora_home: none_home(),
        });
        assert_eq!(find(&checks, "policy-restart").len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-10728: at `worktree-offline` the doctor says what that level keeps an agent from on this machine (Linux: TCP only, localhost
    /// included); at any other level it says nothing of it.
    #[test]
    fn doctor_says_what_the_offline_level_keeps_an_agent_from_here() {
        let dir = tmp("offline");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let inputs = Inputs {
            data_dir: data.clone(),
            socket: dir.join("none.sock"),
            manifests_dir: dir.join("manifests"),
            agora_home: none_home(),
        };
        let offline = |checks: &[Check]| -> Vec<(&'static str, Status)> {
            checks
                .iter()
                .filter(|c| c.id.starts_with("offline-"))
                .map(|c| (c.id, c.status))
                .collect()
        };
        std::fs::write(
            data.join(crate::daemon::POLICY_FILE),
            "sandbox = worktree\n",
        )
        .unwrap();
        assert!(offline(&run_fixture(&inputs)).is_empty());
        std::fs::write(
            data.join(crate::daemon::POLICY_FILE),
            "sandbox = worktree-offline\n",
        )
        .unwrap();
        let got = offline(&run_fixture(&inputs));
        use agora_platform::OfflineConfinement as O;
        let want = match (
            agora_platform::sandbox_supported(),
            agora_platform::offline_confinement(),
        ) {
            (false, _) => vec![],
            (true, O::Full) => vec![("offline-full", Status::Ok)],
            (true, O::NoIp) => vec![("offline-tcp", Status::Warn)],
            (true, O::None) => vec![("offline-unsupported", Status::Warn)],
        };
        assert_eq!(got, want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_says_what_restricts_unix_sockets_and_which_variables_are_scrubbed_or_passed() {
        let dir = tmp("sockets");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let inputs = Inputs {
            data_dir: data.clone(),
            socket: dir.join("none.sock"),
            manifests_dir: dir.join("manifests"),
            agora_home: none_home(),
        };
        let ids = |checks: &[Check]| -> Vec<(&'static str, String)> {
            checks
                .iter()
                .filter(|c| c.id.starts_with("sockets-") || c.id.starts_with("env-"))
                .map(|c| (c.id, c.detail.clone()))
                .collect()
        };
        // Not confined: nothing is said about what confinement does.
        std::fs::write(data.join(crate::daemon::POLICY_FILE), "sandbox = off\n").unwrap();
        assert!(ids(&run_fixture(&inputs)).is_empty());
        std::fs::write(
            data.join(crate::daemon::POLICY_FILE),
            "sandbox = worktree\nsandbox.pass_env = DOCKER_HOST\n",
        )
        .unwrap();
        let got = ids(&run_fixture(&inputs));
        let restriction = match agora_platform::socket_confinement() {
            agora_platform::SocketConfinement::Full if std::env::consts::OS == "windows" => {
                "sockets-token"
            }
            agora_platform::SocketConfinement::Full if std::env::consts::OS == "linux" => {
                "sockets-kernel"
            }
            agora_platform::SocketConfinement::Full => "sockets-profile",
            agora_platform::SocketConfinement::AbstractOnly => "sockets-abstract",
            agora_platform::SocketConfinement::None => "sockets-none",
        };
        assert_eq!(got[0].0, restriction, "{got:?}");
        let scrubbed = &got.iter().find(|c| c.0 == "env-scrubbed").unwrap().1;
        assert!(scrubbed.contains("SSH_AUTH_SOCK") && !scrubbed.contains("DOCKER_HOST"));
        assert_eq!(
            got.iter()
                .find(|c| c.0 == "env-passed")
                .map(|c| c.1.as_str()),
            Some("DOCKER_HOST")
        );
        assert!(!got.iter().any(|c| c.0 == "sockets-pipes-ignored"));
        // ADR-0083 Amendment A: a named pipe listed in `sandbox.sockets` is named as ignored (Windows spellings; other systems have
        // no such names and list nothing).
        std::fs::write(
            data.join(crate::daemon::POLICY_FILE),
            "sandbox = worktree\nsandbox.sockets = //./pipe/docker_engine, ~/x.sock\n",
        )
        .unwrap();
        let got = ids(&run_fixture(&inputs));
        let ignored = got.iter().find(|c| c.0 == "sockets-pipes-ignored");
        if std::env::consts::OS == "windows" {
            let detail = &ignored.expect("the pipe is named").1;
            assert!(
                detail.contains("docker_engine") && !detail.contains("x.sock"),
                "{detail}"
            );
        } else {
            assert!(ignored.is_none(), "{got:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0047 decision 1: a policy file that exists and cannot be read (here: a folder) fails the doctor, naming the file; a readable
    /// one does not.
    #[test]
    fn an_unreadable_policy_file_is_a_failure_that_names_it() {
        let dir = tmp("policy-unreadable");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let inputs = Inputs {
            data_dir: data.clone(),
            socket: dir.join("none.sock"),
            manifests_dir: dir.join("manifests"),
            agora_home: none_home(),
        };
        let file = data.join(crate::daemon::POLICY_FILE);
        std::fs::write(&file, "sandbox = off\n").unwrap();
        assert!(find(&run_fixture(&inputs), "policy-unreadable").is_empty());
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir_all(&file).unwrap();
        let checks = run_fixture(&inputs);
        let c = find(&checks, "policy-unreadable");
        assert_eq!(c.len(), 1, "{checks:?}");
        assert_eq!(
            (c[0].status, c[0].detail.as_str()),
            (Status::Fail, file.display().to_string().as_str())
        );
        // Nothing is said of lines nobody read, and no limited device is named as why commands need a signature.
        for id in [
            "policy-restart",
            "policy-changed",
            "policy-problems",
            "signed-commands-team",
        ] {
            assert!(find(&checks, id).is_empty(), "{id}: {checks:?}");
        }
        assert_eq!(find(&checks, "signed-commands").len(), 1, "{checks:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A `signed_commands` line without `=` gates commands by itself: the devices limited to some projects are not named for it.
    #[test]
    fn a_broken_signed_commands_line_is_not_laid_on_the_limited_devices() {
        let c = authority_of("authority-signed-line", "signed_commands\n", "");
        assert_eq!(find(&c, "signed-commands-unparseable").len(), 1, "{c:?}");
        assert_eq!(find(&c, "signed-commands").len(), 1, "{c:?}");
        assert!(find(&c, "signed-commands-team").is_empty(), "{c:?}");
    }

    /// A `github.toml` that is there and gives nothing is named; a missing or a good one is not.
    #[test]
    fn a_github_file_that_gives_nothing_is_named() {
        let dir = tmp("github-config");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let inputs = Inputs {
            data_dir: data.clone(),
            socket: dir.join("none.sock"),
            manifests_dir: dir.join("manifests"),
            agora_home: none_home(),
        };
        let file = data.join("github.toml");
        let named = || {
            run_fixture(&inputs)
                .into_iter()
                .filter(|c| c.id.starts_with("github-config-"))
                .map(|c| (c.id, c.status, c.detail))
                .collect::<Vec<_>>()
        };
        let path = file.display().to_string();
        assert_eq!(named(), vec![]);
        std::fs::write(&file, "").unwrap();
        assert_eq!(named(), vec![]);
        std::fs::write(&file, "bindings = [\n").unwrap();
        assert_eq!(
            named(),
            vec![("github-config-invalid", Status::Warn, path.clone())]
        );
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(
            named(),
            vec![("github-config-unreadable", Status::Warn, path)]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A ledger and a hub certificate that are there and are none are named, and a folder open to others (where modes say so).
    #[test]
    fn a_broken_ledger_a_broken_hub_certificate_and_an_open_folder_are_named() {
        let dir = tmp("broken-files");
        let data = dir.join("data");
        agora_platform::ensure_private_dir(&data).unwrap();
        let inputs = Inputs {
            data_dir: data.clone(),
            socket: dir.join("none.sock"),
            manifests_dir: dir.join("manifests"),
            agora_home: dir.join("home"),
        };
        let (ledger, ca) = (
            data.join("sessions/ledger.json"),
            dir.join("home/link/ca.pem"),
        );
        for file in [&ledger, &ca] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        }
        let named = || {
            run_fixture(&inputs)
                .into_iter()
                .filter(|c| ["folder-open", "ledger-unreadable", "link-ca-invalid"].contains(&c.id))
                .map(|c| {
                    assert_eq!(c.status, Status::Warn, "{c:?}");
                    (c.id, PathBuf::from(c.detail))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(named(), vec![]);
        // Valid JSON that is no ledger is set aside too, and a certificate's first line alone is no certificate.
        std::fs::write(&ledger, "{}").unwrap();
        std::fs::write(&ca, "-----BEGIN CERTIFICATE-----\n").unwrap();
        assert_eq!(
            named(),
            vec![
                ("ledger-unreadable", ledger.clone()),
                ("link-ca-invalid", ca.clone())
            ]
        );
        std::fs::remove_file(&ledger).unwrap();
        std::fs::remove_file(&ca).unwrap();
        drop(crate::ledger::Ledger::open(&data, 1).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let open = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&data, open).unwrap();
            // Nobody reaches it where a folder above it is closed, as a Mac's own temporary folder is.
            let reached = agora_platform::folder_access(&data).unwrap()
                == agora_platform::FolderAccess::OpenToOthers;
            let expected = reached.then(|| ("folder-open", data.clone()));
            assert_eq!(named(), Vec::from_iter(expected));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// G014: a `sandbox.write` grant that reaches the user's terminals is named, with its line; a read grant of them, or an ordinary
    /// write folder, is not.
    #[test]
    fn a_write_grant_that_reaches_the_terminals_is_named() {
        if !agora_platform::reaches_terminals(Path::new("/dev/pts"))
            || !Path::new("/dev/pts").exists()
        {
            return;
        }
        let dir = tmp("policy-terminals");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let here = dir.join("here");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(
            data.join(crate::daemon::POLICY_FILE),
            format!(
                "sandbox = worktree\nsandbox.read = /dev/pts\nsandbox.write = /dev/pts, /dev, {}\n",
                here.display()
            ),
        )
        .unwrap();
        let inputs = Inputs {
            data_dir: data.clone(),
            socket: dir.join("none.sock"),
            manifests_dir: dir.join("manifests"),
            agora_home: none_home(),
        };
        let named: Vec<(String, Status)> = run_fixture(&inputs)
            .into_iter()
            .filter(|c| c.id == "policy-write-terminals")
            .map(|c| (c.detail, c.status))
            .collect();
        assert_eq!(
            named,
            [
                ("sandbox.write = /dev/pts".to_string(), Status::Warn),
                ("sandbox.write = /dev".to_string(), Status::Warn)
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sandbox_policy_paths_that_cannot_be_used_are_named_with_their_line() {
        let dir = tmp("policy-paths");
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let here = dir.join("here");
        std::fs::create_dir_all(&here).unwrap();
        let gone = dir.join("not-there");
        std::fs::write(
            data.join(crate::daemon::POLICY_FILE),
            format!(
                "sandbox = worktree\nsandbox.read = {}, relative/dir\nsandbox.write = {}, ../up\n",
                here.display(),
                gone.display()
            ),
        )
        .unwrap();
        let inputs = Inputs {
            data_dir: data.clone(),
            socket: dir.join("none.sock"),
            manifests_dir: dir.join("manifests"),
            agora_home: none_home(),
        };
        let checks = run_fixture(&inputs);
        let found = |id: &str| -> Vec<String> {
            checks
                .iter()
                .filter(|c| c.id == id)
                .map(|c| c.detail.clone())
                .collect()
        };
        assert_eq!(
            found("policy-path-dropped"),
            ["sandbox.read = relative/dir", "sandbox.write = ../up"]
        );
        assert_eq!(
            found("policy-path-missing"),
            [format!("sandbox.write = {}", gone.display())]
        );
        assert!(checks
            .iter()
            .filter(|c| c.id.starts_with("policy-path"))
            .all(|c| c.status == Status::Warn));
        // With confinement off the paths do not matter and nothing is said.
        std::fs::write(
            data.join(crate::daemon::POLICY_FILE),
            "sandbox = off\nsandbox.read = relative/dir\n",
        )
        .unwrap();
        assert!(!run_fixture(&inputs)
            .iter()
            .any(|c| c.id.starts_with("policy-path")));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// t-15947: one doctor reads the agent descriptions once and hands that reading to every check, also to the ones its caller adds.
    #[test]
    fn one_doctor_reads_the_agent_descriptions_once() {
        let d = tmp("one-reading");
        let inputs = Inputs {
            data_dir: d.join("data"),
            socket: d.join("node.sock"),
            manifests_dir: d.join("manifests"),
            agora_home: none_home(),
        };
        std::fs::create_dir_all(&inputs.data_dir).unwrap();
        std::fs::create_dir_all(&inputs.manifests_dir).unwrap();
        crate::supervisor::fake_agent_bin::hide_installed_host(&d, &inputs.manifests_dir);
        let count = || crate::manifests::READINGS.with(std::cell::Cell::get);
        let before = count();
        let (checks, reading) = run_reading(&inputs);
        assert_eq!(count() - before, 1);
        assert!(!find(&checks, "manifests").is_empty(), "{checks:?}");
        assert!(!find(&checks, "credential-none").is_empty(), "{checks:?}");
        holder_checks(&d, &reading);
        assert_eq!(count() - before, 1);
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-15947: what doctor says of a manifests folder with every sort of file in it, and of one it cannot list.
    #[test]
    fn every_sort_of_folder_file_is_said_as_before() {
        let d = tmp("folder-files");
        let m = d.join("m");
        let said = |dir: &Path| -> Vec<String> {
            manifests(dir, &none_home(), &Default::default(), &[], None)
                .iter()
                .filter(|c| c.id.starts_with("manifest-"))
                .map(|c| {
                    let file = c.args.iter().find(|(k, _)| *k == "file");
                    let file = file.map(|(_, v)| v.as_str()).unwrap_or_default();
                    format!("{} {:?} {} {file}", c.id, c.status, c.detail)
                })
                .collect()
        };
        assert!(said(&m).is_empty(), "no folder");
        let old = include_str!("manifests/fixtures/wrongstack-v0.2.0.toml");
        // A folder's name in the place of a file: it cannot be read.
        std::fs::create_dir_all(m.join("a-folder.toml")).unwrap();
        std::fs::write(m.join("broken.toml"), "kind = ").unwrap();
        std::fs::write(
            m.join("codex.toml"),
            "kind = \"codex\"\ndisplay_name = \"C\"\nversion = \"2026.1.1.1\"\nmin_engine = 1\n[process]\nlaunch = [\"codex\"]\n",
        )
        .unwrap();
        std::fs::write(
            m.join("mine.toml"),
            "kind = \"mine\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"mine-xyz\"]\n",
        )
        .unwrap();
        std::fs::write(m.join("wrongstack.toml"), old).unwrap();
        assert_eq!(
            said(&m),
            [
                "manifest-invalid Warn a-folder.toml ",
                "manifest-parse Warn broken.toml ",
                "manifest-older Warn codex codex.toml",
                "manifest-passed-over Ok wrongstack wrongstack.toml",
            ]
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-15947: of two files of one kind the later one counts. An unchanged old copy after the person's own file is what the node uses,
    /// so doctor warns about it as an older copy and does not also say that it was passed over.
    #[test]
    fn of_two_files_of_one_kind_doctor_names_the_one_the_node_uses() {
        let d = tmp("two-of-a-kind");
        std::fs::write(
            d.join("a-mine.toml"),
            "kind = \"wrongstack\"\ndisplay_name = \"W\"\nversion = \"9999\"\nmin_engine = 1\n[process]\nlaunch = [\"mine-xyz\"]\n",
        )
        .unwrap();
        std::fs::write(
            d.join("b-copy.toml"),
            include_str!("manifests/fixtures/wrongstack-v0.2.0.toml"),
        )
        .unwrap();
        let used = crate::manifests::load(&d).0;
        let used = used.iter().find(|l| l.manifest.kind == "wrongstack");
        assert_eq!(
            used.unwrap().source,
            crate::manifests::Source::Folder(d.join("b-copy.toml"))
        );
        let checks = manifests(&d, &none_home(), &Default::default(), &[], None);
        assert_eq!(find(&checks, "manifest-older").len(), 1, "{checks:?}");
        assert!(find(&checks, "manifest-passed-over").is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-15947: doctor judges the folder by the list the node uses. An unchanged copy of the built-in description is passed over by the
    /// node once a signed list brings newer rules for that kind, and doctor says so; without a list it replaces the built-in one. The
    /// version it is compared with for "older" stays the shipped one: a person's copy is not called old because of the list.
    #[test]
    fn a_copy_the_node_passes_over_for_a_signed_list_is_said() {
        let d = tmp("passed-for-list");
        // Only a copy of a released description counts as unchanged, so a kind changed since the last release cannot serve here.
        let (shipped, table) = crate::manifests::BUILT_IN
            .iter()
            .map(|(_, text)| (*text, text.parse::<toml::Table>().unwrap()))
            .find(|(text, table)| {
                table.contains_key("rules")
                    && crate::manifests::released_copy(table["kind"].as_str().unwrap(), text)
            })
            .expect("a shipped kind with rules, unchanged since its release");
        let kind = table["kind"].as_str().unwrap();
        let mut rules = toml::Table::new();
        for k in ["detection", "anchor", "rules"] {
            if let Some(v) = table.get(k) {
                rules.insert(k.into(), v.clone());
            }
        }
        let list = agora_adapters::rules_update::RulesList {
            version: 1,
            expires_ms: u64::MAX,
            entries: vec![agora_adapters::rules_update::RulesEntry {
                kind: kind.into(),
                manifest_version: format!("{}.1", table["version"].as_str().unwrap()),
                min_engine: 1,
                rules_toml: toml::to_string(&rules).unwrap(),
            }],
        };
        let said = |rules| -> Vec<(&'static str, String)> {
            manifests(&d, &none_home(), &Default::default(), &[], rules)
                .into_iter()
                .filter(|c| c.id.starts_with("manifest-"))
                .map(|c| (c.id, c.detail))
                .collect()
        };
        std::fs::write(d.join("copy.toml"), shipped).unwrap();
        assert!(said(None).is_empty());
        assert_eq!(
            said(Some(&list)),
            [("manifest-passed-over", kind.to_string())]
        );
        std::fs::write(d.join("copy.toml"), format!("{shipped}# mine\n")).unwrap();
        assert!(said(Some(&list)).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-15503: doctor and the node's load agree: an unchanged copy of an older shipped manifest is said as information (the built-in
    /// one is used), not warned about as an older copy that replaces it.
    #[test]
    fn an_unchanged_shipped_copy_is_information_not_a_warning() {
        let dir = tmp("passed-over-manifests");
        std::fs::write(
            dir.join("wrongstack.toml"),
            include_str!("manifests/fixtures/wrongstack-v0.2.0.toml"),
        )
        .unwrap();
        let checks = manifests(&dir, &none_home(), &Default::default(), &[], None);
        assert!(find(&checks, "manifest-older").is_empty(), "{checks:?}");
        let said = find(&checks, "manifest-passed-over");
        assert_eq!(said.len(), 1, "{checks:?}");
        assert_eq!(said[0].detail, "wrongstack");
        assert_eq!(said[0].status, Status::Ok);
        assert!(said[0]
            .args
            .iter()
            .any(|(k, v)| *k == "file" && v == "wrongstack.toml"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_manifest_older_than_the_built_in_one_is_warned_about() {
        let dir = tmp("older-manifests");
        let shipped = crate::manifests::BUILT_IN
            .iter()
            .find(|(n, _)| *n == "claude-code.toml")
            .unwrap()
            .1;
        let version = shipped
            .lines()
            .find(|l| l.starts_with("version = "))
            .unwrap()
            .to_string();
        let with = |v: &str| shipped.replace(&version, &format!("version = \"{v}\""));
        // Older: warned, and the file (not its path) is named.
        std::fs::write(dir.join("claude-code.toml"), with("2026.01.01.1")).unwrap();
        // The same version, a newer one and a kind with no built-in one are fine.
        std::fs::write(dir.join("codex.toml"), {
            let c = crate::manifests::BUILT_IN
                .iter()
                .find(|(n, _)| *n == "codex.toml")
                .unwrap()
                .1;
            c.to_string()
        })
        .unwrap();
        std::fs::write(
            dir.join("mine.toml"),
            "kind = \"mine\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"mine\"]\n",
        )
        .unwrap();
        let checks = manifests(&dir, &none_home(), &Default::default(), &[], None);
        let older = find(&checks, "manifest-older");
        assert_eq!(older.len(), 1, "{checks:?}");
        assert_eq!(older[0].detail, "claude-code");
        assert!(older[0]
            .args
            .iter()
            .any(|(k, v)| *k == "file" && v == "claude-code.toml"));
        assert!(older[0]
            .args
            .iter()
            .any(|(k, v)| *k == "from" && v == "2026.01.01.1"));
        // A newer folder copy is not warned about.
        std::fs::write(dir.join("claude-code.toml"), with("2099.01.01.1")).unwrap();
        assert!(find(
            &manifests(&dir, &none_home(), &Default::default(), &[], None),
            "manifest-older"
        )
        .is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_versions_compare_part_by_part_and_other_shapes_are_not_compared() {
        assert!(version_older("2026.11.09.1", "2026.11.13.1"));
        assert!(version_older("2026.11.13.1", "2026.11.13.2"));
        assert!(version_older("2026.9.30.1", "2026.11.1.1")); // numbers, not text
        assert!(!version_older("2026.11.13.1", "2026.11.13.1"));
        assert!(!version_older("2027.1.1.1", "2026.11.13.1"));
        assert!(version_older("1", "2026.11.13.1")); // a hand-made override with a plain number counts as older
        assert!(!version_older("v2", "2026.11.13.1"));
        assert!(!version_older("", "2026.11.13.1"));
    }

    #[test]
    fn manifests_report_installed_missing_and_invalid() {
        let d = tmp("manifests");
        let m = d.join("m");
        std::fs::create_dir_all(&m).unwrap();
        // `sh` exists on Unix CI; the test only needs some program that is certainly on PATH.
        let present = if cfg!(windows) { "cmd" } else { "sh" };
        std::fs::write(m.join("a.toml"), MANIFEST.replace("LAUNCH", present)).unwrap();
        std::fs::write(
            m.join("b.toml"),
            MANIFEST
                .replace("demo", "ghost")
                .replace("LAUNCH", "definitely-not-installed-xyz"),
        )
        .unwrap();
        std::fs::write(m.join("c.toml"), "not = [valid").unwrap();
        // Each reason a file is not used is said apart: a field that is not valid, a newer engine, a file that cannot be read.
        std::fs::write(
            m.join("d.toml"),
            MANIFEST
                .replace("\"demo\"", "\"Bad Kind\"")
                .replace("LAUNCH", present),
        )
        .unwrap();
        std::fs::write(
            m.join("e.toml"),
            MANIFEST
                .replace("demo", "late")
                .replace("min_engine = 1", "min_engine = 999"),
        )
        .unwrap();
        std::fs::create_dir_all(m.join("f.toml")).unwrap();
        // t-6193: `[waits]` naming a rule the manifest does not have is a field that is not valid.
        std::fs::write(
            m.join("g.toml"),
            format!(
                "{}[waits]\nfirst_run = [\"nowhere\"]\n",
                MANIFEST
                    .replace("demo", "waiting")
                    .replace("LAUNCH", present)
            ),
        )
        .unwrap();
        let checks = manifests(&m, &none_home(), &Default::default(), &[], None);
        assert_eq!(checks[0].id, "manifests");
        assert_eq!(
            checks[0].detail,
            (crate::manifests::load(Path::new("")).0.len() + 2).to_string()
        );
        let of = |kind: &str| checks.iter().find(|c| c.detail == kind).unwrap();
        assert_eq!(of("demo").id, "agent-installed");
        assert_eq!(
            of("demo").args,
            [
                ("program", present.to_string()),
                ("from", "folder".into()),
                ("by", "you".into()),
                ("version", String::new())
            ]
        );
        assert_eq!(of("ghost").id, "agent-missing");
        assert_eq!(of("ghost").args[0].1, "definitely-not-installed-xyz");
        assert_eq!(of("codex").args[1].1, "built-in");
        assert_eq!(of("codex").args[0].1, "codex");
        assert_eq!(find(&checks, "manifest-parse")[0].detail, "c.toml");
        let field = find(&checks, "manifest-field");
        assert_eq!(
            (field[0].detail.as_str(), field[0].args.as_slice()),
            ("d.toml", [("field", "kind".to_string())].as_slice())
        );
        assert_eq!(
            (field[1].detail.as_str(), field[1].args.as_slice()),
            ("g.toml", [("field", "waits".to_string())].as_slice())
        );
        let engine = find(&checks, "manifest-engine");
        assert_eq!(engine[0].detail, "e.toml");
        assert_eq!(
            engine[0].args,
            [
                ("required", "999".to_string()),
                (
                    "supported",
                    agora_adapters::manifest::ENGINE_VERSION.to_string()
                )
            ]
        );
        assert_eq!(find(&checks, "manifest-invalid")[0].detail, "f.toml");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_program_without_the_right_to_run_is_broken_not_missing() {
        if cfg!(windows) {
            return; // no execute bit there
        }
        let d = tmp("broken");
        let m = d.join("m");
        std::fs::create_dir_all(&m).unwrap();
        let prog = d.join("agent-bin");
        std::fs::write(&prog, "#!/bin/sh\n").unwrap();
        agora_platform::set_executable(&prog, false).unwrap();
        let text = MANIFEST.replace("LAUNCH", &prog.display().to_string());
        std::fs::write(m.join("a.toml"), &text).unwrap();
        let of = |checks: &[Check]| checks.iter().find(|c| c.detail == "demo").unwrap().id;
        assert_eq!(
            of(&manifests(&m, &none_home(), &Default::default(), &[], None)),
            "agent-broken"
        );
        agora_platform::set_executable(&prog, true).unwrap();
        assert_eq!(
            of(&manifests(&m, &none_home(), &Default::default(), &[], None)),
            "agent-installed"
        );
        std::fs::remove_file(&prog).unwrap();
        assert_eq!(
            of(&manifests(&m, &none_home(), &Default::default(), &[], None)),
            "agent-missing"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_program_agora_installed_comes_first_and_is_told_apart_from_the_users_own() {
        let d = tmp("installed-by");
        let m = d.join("m");
        let home = d.join("home");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(
            m.join("a.toml"),
            MANIFEST.replace("LAUNCH", "installed-by-agora-xyz"),
        )
        .unwrap();
        let of = |checks: Vec<Check>| checks.into_iter().find(|c| c.detail == "demo").unwrap();
        // Nothing installed and nothing on PATH.
        assert_eq!(
            of(manifests(&m, &home, &Default::default(), &[], None)).id,
            "agent-missing"
        );
        installed_layout(&home, "1.2.3", "installed-by-agora-xyz");
        let c = of(manifests(&m, &home, &Default::default(), &[], None));
        assert_eq!(c.id, "agent-installed");
        assert!(c.args.contains(&("by", "agora".to_string())));
        assert!(c.args.contains(&("version", "1.2.3".to_string())));
        // The installed one is the one to start, by its full path; another name is left to the PATH.
        let start = start_program(&home, "installed-by-agora-xyz");
        assert!(
            Path::new(&start).is_absolute() && Path::new(&start).is_file(),
            "{start}"
        );
        assert_eq!(start_program(&home, "other-xyz"), "other-xyz");
        assert_eq!(
            start_program(&none_home(), "installed-by-agora-xyz"),
            "installed-by-agora-xyz"
        );
        // The installed copy made unsafe: not used, and doctor says why.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = home.join("agents");
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
            let checks = manifests(&m, &home, &Default::default(), &[], None);
            assert_eq!(of(checks.clone()).id, "agent-missing");
            assert_eq!(find(&checks, "agent-unsafe").len(), 1);
            assert_eq!(
                start_program(&home, "installed-by-agora-xyz"),
                "installed-by-agora-xyz"
            );
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        // A program found only through a full path is "installed by you".
        let own = d.join("own-agent");
        std::fs::write(&own, "#!/bin/sh\n").unwrap();
        agora_platform::set_executable(&own, true).unwrap();
        std::fs::write(
            m.join("a.toml"),
            // Forward slashes: a Windows path's backslashes are escapes inside a TOML string.
            MANIFEST.replace("LAUNCH", &own.display().to_string().replace('\\', "/")),
        )
        .unwrap();
        let c = of(manifests(&m, &home, &Default::default(), &[], None));
        assert_eq!(c.id, "agent-installed");
        assert!(c.args.contains(&("by", "you".to_string())));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The worktrees folder: open to another user is a note with the folder; closed or missing says nothing.
    #[test]
    fn a_worktrees_folder_others_can_enter_is_a_note_and_a_closed_one_says_nothing() {
        let root = test_base().join(format!("agora-doctor-wt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let folder = root.join("worktrees");
        let missing = worktree_folder_checks(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        open_to_others(&root, &folder);
        let open = worktree_folder_checks(&folder);
        agora_platform::ensure_private_dir(&folder).unwrap();
        let closed = worktree_folder_checks(&folder);
        let _ = std::fs::remove_dir_all(&root);
        assert!(missing.is_empty(), "{missing:?}");
        assert_eq!(open.len(), 1, "{open:?}");
        assert_eq!(open[0].id, "worktrees-open");
        assert_eq!(open[0].status, Status::Warn);
        assert_eq!(open[0].detail, folder.display().to_string());
        assert!(closed.is_empty(), "{closed:?}");
    }

    /// Where the test's folder goes: on Unix under /tmp, which everyone may pass through (a temporary folder under a closed parent, as
    /// on macOS, would be unreachable by others whatever its own bits).
    #[cfg(unix)]
    fn test_base() -> PathBuf {
        PathBuf::from("/tmp")
    }

    #[cfg(windows)]
    fn test_base() -> PathBuf {
        std::env::temp_dir()
    }

    /// Lets other users into `folder`: other permission bits on Unix; on Windows Everyone through what `root` passes on.
    #[cfg(unix)]
    fn open_to_others(_root: &Path, folder: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(windows)]
    fn open_to_others(root: &Path, _folder: &Path) {
        let out = Command::new("icacls")
            .arg(root)
            .args(["/grant", "*S-1-1-0:(OI)(CI)(RX)"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }

    #[test]
    fn unwritable_data_dir_is_a_failure() {
        let d = tmp("ro");
        // A file where the directory should be cannot be created or written into.
        let blocker = d.join("file");
        std::fs::write(&blocker, b"x").unwrap();
        let c = data_dir(&blocker.join("sub"));
        assert_eq!(c.status, Status::Fail);
        assert!(!healthy(&[c]));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_service_with_few_open_files_left_is_named() {
        let said = |open: u64, limit: u64| {
            open_files_checks(&[("node", 7)], |_| Some((open, limit)))
                .pop()
                .map(|c| (c.id, c.status, c.detail, c.args))
        };
        assert_eq!(said(62, 1024), None);
        assert_eq!(said(768, 1024), None, "a quarter is left");
        let args = |open: &str| vec![("open", open.to_string()), ("limit", "1024".to_string())];
        assert_eq!(
            said(769, 1024),
            Some(("open-files", Status::Warn, "node".into(), args("769")))
        );
        assert_eq!(
            said(1009, 1024),
            Some(("open-files", Status::Fail, "node".into(), args("1009")))
        );
        assert!(open_files_checks(&[("hub", 7)], |_| None).is_empty());
        // This process, read as `agora doctor` reads a service.
        #[cfg(target_os = "linux")]
        {
            let (open, limit) = agora_platform::open_files_of(std::process::id()).unwrap();
            assert_eq!(Some(limit), agora_platform::open_files_limit());
            assert!(open > 2 && open < limit, "{open} of {limit}");
        }
    }

    #[test]
    fn on_path_finds_real_programs_only() {
        assert!(on_path(if cfg!(windows) { "cmd" } else { "sh" }));
        assert!(!on_path("definitely-not-installed-xyz"));
    }

    /// #1262: a program that is neither installed by agora nor on the node's PATH is found in the kind's install folders, and the
    /// launch starts that copy by its full path; one on the PATH is left to the PATH as before; a path-like name is never looked up there.
    #[test]
    #[cfg(unix)]
    fn a_program_in_its_installers_folder_is_found_after_the_path() {
        let d = tmp("install-dirs");
        let dir = d.join(".tool/bin");
        std::fs::create_dir_all(&dir).unwrap();
        let program = "agora-install-dir-probe-xyz";
        std::fs::write(dir.join(program), "#!/bin/sh\n").unwrap();
        agora_platform::set_executable(&dir.join(program), true).unwrap();
        let home = none_home();
        assert_eq!(locate_in(&home, program), None, "not on the PATH");
        assert_eq!(
            locate_with(&home, program, std::slice::from_ref(&dir)),
            Some(Found::You(dir.join(program)))
        );
        assert_eq!(locate_with(&home, program, &[]), None);
        assert_eq!(
            start_program_with(&home, program, std::slice::from_ref(&dir)),
            dir.join(program).to_str().unwrap()
        );
        assert_eq!(start_program_with(&home, program, &[]), program);
        // On the PATH: the PATH's, as before (the name stays for the launch's own search).
        assert_eq!(
            start_program_with(&home, "sh", std::slice::from_ref(&dir)),
            "sh"
        );
        // A path-like name is not looked up in the folders.
        assert_eq!(
            locate_with(&home, &format!("x/{program}"), std::slice::from_ref(&dir)),
            None
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[cfg(unix)]
    fn a_path_file_without_the_right_to_run_is_passed_over_for_a_later_runnable_one() {
        // F66: the launch skips the first copy, so the doctor must not call the program broken.
        let d = tmp("path-order");
        let (a, b) = (d.join("a"), d.join("b"));
        for dir in [&a, &b] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("f66-agent"), "#!/bin/sh\n").unwrap();
        }
        agora_platform::set_executable(&a.join("f66-agent"), false).unwrap();
        agora_platform::set_executable(&b.join("f66-agent"), true).unwrap();
        let paths = std::env::join_paths([&a, &b]).unwrap();
        assert_eq!(search(&paths, "f66-agent"), Some(b.join("f66-agent")));
        // None can run: the first file is named, so the doctor reports it broken rather than missing.
        agora_platform::set_executable(&b.join("f66-agent"), false).unwrap();
        assert_eq!(search(&paths, "f66-agent"), Some(a.join("f66-agent")));
        assert_eq!(search(&paths, "f66-none"), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_left_at_the_probe_name_neither_fails_the_data_dir_nor_is_removed() {
        // F67: a writable folder is reported writable, and a file this run did not make is kept.
        let d = tmp("stale-probe");
        // The first name tried, which is the only one the old code tried: there it failed the check and removed the file.
        let stale = d.join(format!(".doctor-{}", std::process::id()));
        std::fs::write(&stale, "not doctor's").unwrap();
        assert_eq!(data_dir(&d).status, Status::Ok);
        assert_eq!(std::fs::read_to_string(&stale).unwrap(), "not doctor's");
        // Only the stale file is left: the run's own probe is gone.
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[cfg(unix)]
    fn a_version_probe_that_does_not_end_is_killed_and_counts_as_not_working() {
        // F68: fake programs only. One that answers, one that never ends, one whose background child keeps the output open.
        let d = tmp("version-timeout");
        // Each script is written by a child process (`cp`), never through a descriptor of this process: a sibling test thread that
        // forks while this process holds a script open for writing hands that descriptor to its child, which keeps it until it execs,
        // and the script then cannot be run (ETXTBSY). Held past `output_within`'s one second of retries, that is exactly the
        // answering program's "no version" seen twice on Ubuntu CI (run on 1b4e614d and before), given by holding it 1.5 s.
        let script = |name: &str, body: &str| {
            let p = d.join(name);
            let text = d.join(format!("{name}.text"));
            std::fs::write(&text, format!("#!/bin/sh\n{body}\n")).unwrap();
            let copied = Command::new("cp").arg(&text).arg(&p).status().unwrap();
            assert!(copied.success(), "copy {name}");
            agora_platform::set_executable(&p, true).unwrap();
            p.display().to_string()
        };
        let short = std::time::Duration::from_millis(500);
        // A program that ends gets all the time it needs (a loaded CI runner took over 500 ms to start `sh`, run 46263382550);
        // it ends at once, so this costs nothing. Only the ones that never end get the short limit.
        let enough = std::time::Duration::from_secs(10);
        let good = script("good", "echo 'fake 1.0'");
        // Said with the step that missed: Ubuntu CI saw `None` here twice, with no way to tell a spawn error from a slow end.
        match version_said(&good, enough) {
            Ok(v) => assert_eq!(v, "fake 1.0"),
            Err(why) => panic!("the answering program gave no version: {why:?}"),
        }
        let failing = script("failing", "echo 'fake 1.0'; exit 3");
        assert_eq!(version_of(&failing, enough), None);
        for (name, body) in [
            ("stuck", "echo $$ > \"$0.pid\"; exec sleep 600"),
            (
                "holder",
                "sh -c 'echo $$ > \"$0.pid\"; exec sleep 600' \"$0\" &",
            ),
        ] {
            let p = script(name, body);
            let began = std::time::Instant::now();
            assert_eq!(version_of(&p, short), None, "{name}");
            assert!(
                began.elapsed() < std::time::Duration::from_secs(5),
                "{name}"
            );
            // Killed before it wrote its pid (a slow start): nothing of it is left to look for.
            let Ok(pid) = std::fs::read_to_string(format!("{p}.pid")) else {
                continue;
            };
            let gone = (0..200).any(|_| {
                let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
                // Gone, or a zombie no longer running (its parent reaps it).
                let dead = stat.map_or(true, |s| s.contains(") Z "));
                if !dead {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                dead
            });
            assert!(gone || !cfg!(target_os = "linux"), "{name} still running");
        }
        // Review of #921: the output kept is bounded, and a program that writes more than that is drained, not stalled.
        let chatty = script(
            "chatty",
            "echo 'fake 2.0'; head -c 3000000 /dev/zero | tr '\\0' x",
        );
        let v = version_of(&chatty, std::time::Duration::from_secs(5)).unwrap_or_default();
        assert!(
            v.starts_with("fake 2.0") && v.len() <= VERSION_MAX,
            "{}",
            v.len()
        );
        // The identity's `git config` reads are time-limited the same way: one that does not end reads as not set.
        let stuck = script("stuck-config", "exec sleep 600");
        let answering = script("answering-config", "printf 'Someone\\0'");
        let began = std::time::Instant::now();
        assert!(identity_missing_within(
            |_| Some(Command::new(&stuck)),
            short
        ));
        assert!(began.elapsed() < std::time::Duration::from_secs(5));
        assert!(!identity_missing_within(
            |_| Some(Command::new(&answering)),
            short
        ));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn authority_of(name: &str, policy: &str, trusted: &str) -> Vec<Check> {
        let d = tmp(name);
        if !policy.is_empty() {
            std::fs::write(d.join(crate::daemon::POLICY_FILE), policy).unwrap();
        }
        if !trusted.is_empty() {
            std::fs::write(d.join(crate::approvals::TRUSTED_DEVICES_FILE), trusted).unwrap();
        }
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        let out = authority(&d, &p, 1_000);
        let _ = std::fs::remove_dir_all(&d);
        out
    }

    /// t-6331: the agents standing by now are named; none, no line.
    #[test]
    fn the_agents_standing_by_now_are_named() {
        let d = tmp("standing");
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        assert!(find(&authority(&d, &p, 1_000), "mesh-stand").is_empty());
        std::fs::write(
            d.join(crate::mesh_notice::AUDIT_FILE),
            "900 mesh_notice agent-7 count=0 stand parked\n",
        )
        .unwrap();
        let c = authority(&d, &p, 1_000);
        let s = find(&c, "mesh-stand");
        assert_eq!(s.len(), 1, "{c:?}");
        assert_eq!((s[0].status, s[0].detail.as_str()), (Status::Ok, "agent-7"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-12464: the runs a restarted node cannot wake are a warning naming them, gone with the file.
    #[test]
    fn a_host_run_from_before_the_nodes_restart_is_a_warning() {
        let d = tmp("host-restarted");
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        assert!(find(&authority(&d, &p, 1_000), "mesh-host-restarted").is_empty());
        let mut s = crate::mesh_standby::Standby::open(Some(&d));
        s.note_host_restarted(["agent-7", "agent-9"].map(agora_core::AgentId::new).into());
        let c = authority(&d, &p, 1_000);
        let w = find(&c, "mesh-host-restarted");
        assert_eq!(w.len(), 1, "{c:?}");
        assert_eq!(
            (w[0].status, w[0].detail.as_str()),
            (Status::Warn, "agent-7, agent-9")
        );
        s.note_host_restarted(Default::default());
        assert!(find(&authority(&d, &p, 1_000), "mesh-host-restarted").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0167: a run held at the standby budget within the hour is a warning naming it, with the limit.
    #[test]
    fn a_run_held_at_the_standby_budget_is_a_warning() {
        let d = tmp("standby-budget");
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        assert!(find(&authority(&d, &p, 1_000), "mesh-standby-budget").is_empty());
        std::fs::write(
            d.join(crate::mesh_notice::AUDIT_FILE),
            "900 mesh_notice agent-7 count=3 skipped reason=budget\n",
        )
        .unwrap();
        let c = authority(&d, &p, 1_000);
        let w = find(&c, "mesh-standby-budget");
        assert_eq!(w.len(), 1, "{c:?}");
        assert_eq!(
            (w[0].status, w[0].detail.as_str()),
            (Status::Warn, "agent-7")
        );
        assert_eq!(w[0].args, [("limit", "20".to_string())]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-15546: the numbers in force are named, and a value that was not taken is a warning with its line.
    #[test]
    fn the_wake_numbers_in_force_and_a_value_not_taken_are_named() {
        let d = tmp("wake-numbers");
        let file = d.join(crate::daemon::POLICY_FILE);
        for (text, seconds, wakes, ignored) in [
            ("", "120", "20", &[][..]),
            (
                "mesh.wake_quiet = 5m\nmesh.wakes_per_hour = 40\n",
                "300",
                "40",
                &[],
            ),
            (
                "mesh.wake_quiet = 5s\nmesh.wakes_per_hour = 40\n",
                "120",
                "40",
                &["mesh.wake_quiet = 5s"],
            ),
        ] {
            std::fs::write(&file, text).unwrap();
            let c = authority(&d, &crate::daemon::read_policy(&file), 1_000);
            let n = find(&c, "mesh-wake-numbers");
            assert_eq!(n.len(), 1, "{c:?}");
            assert_eq!(
                n[0].args,
                [
                    ("seconds", seconds.to_string()),
                    ("wakes", wakes.to_string())
                ]
            );
            let warned: Vec<_> = find(&c, "mesh-wake-number-ignored")
                .iter()
                .map(|c| (c.status, c.detail.as_str().to_string()))
                .collect();
            let want: Vec<_> = ignored
                .iter()
                .map(|l| (Status::Warn, l.to_string()))
                .collect();
            assert_eq!(warned, want);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    fn key(n: u8) -> String {
        format!("04{}", format!("{n:02x}").repeat(64))
    }

    /// t-15485: a hub record set aside for another Agora is named; the one in use and what is noted beside it are not.
    #[test]
    fn a_hub_record_kept_from_an_agora_this_machine_left_is_named() {
        let d = tmp("record-left");
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        for name in [
            "hub-record",
            "hub-record.before",
            "hub-record.before.left-ab.5",
        ] {
            std::fs::write(d.join(name), b"x").unwrap();
        }
        assert!(find(&authority(&d, &p, 1_000), "hub-record-kept-aside").is_empty());
        let left = d.join("hub-record.left-ab.5");
        std::fs::write(&left, b"x").unwrap();
        let c = authority(&d, &p, 1_000);
        let got = find(&c, "hub-record-kept-aside");
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].status, got[0].detail.clone()),
            (Status::Ok, left.display().to_string())
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0212: each activity record kept from an Agora before is named with its size; other files beside the log are not.
    #[test]
    fn an_activity_record_kept_from_another_agora_is_named_with_its_size() {
        let d = tmp("kept-aside");
        let events = d.join("events");
        std::fs::create_dir_all(&events).unwrap();
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        for name in ["events.log", "events.hub-ab.5.ack", "events.local.5.log"] {
            std::fs::write(events.join(name), b"x").unwrap();
        }
        assert!(find(&authority(&d, &p, 1_000), "activity-kept-aside").is_empty());
        std::fs::write(events.join("events.hub-ab.5.log"), b"x").unwrap();
        std::fs::write(events.join("events.hub-cd.9.log"), vec![0; 3 * 512 * 1024]).unwrap();
        let c = authority(&d, &p, 1_000);
        let got: Vec<_> = find(&c, "activity-kept-aside")
            .iter()
            .map(|c| (c.status, c.detail.clone(), c.args.clone()))
            .collect();
        let line = |name: &str, size: &str| {
            let path = events.join(name).display().to_string();
            (Status::Ok, path, vec![("size", size.to_string())])
        };
        assert_eq!(
            got,
            [
                line("events.hub-ab.5.log", "0.1"),
                line("events.hub-cd.9.log", "1.5")
            ]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0212: a record that could not be set aside, so nothing is dialled, is a warning naming the folder and why.
    #[test]
    fn a_record_that_could_not_be_set_aside_is_a_warning() {
        let d = tmp("not-set-aside");
        let code = crate::link_state::RECORD_NOT_SET_ASIDE;
        crate::link_state::LinkState::down(code, "disk full").write(&d);
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        let c = authority(&d, &p, 1_000);
        let w = find(&c, "hub-record-not-set-aside");
        assert_eq!(w.len(), 1, "{c:?}");
        assert_eq!(w[0].detail, d.join("events").display().to_string());
        assert_eq!(w[0].args, [("reason", "disk full".to_string())]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-6238: a refused event (as the running node wrote it for `agora status`) is a warning naming its number; another link state,
    /// or none, is not.
    #[test]
    fn a_refused_event_is_a_warning_naming_its_number() {
        let checks = |state: Option<crate::link_state::LinkState>| {
            let d = tmp("event-refused");
            if let Some(s) = state {
                s.write(&d);
            }
            let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
            let out = authority(&d, &p, 1_000);
            let _ = std::fs::remove_dir_all(&d);
            out
        };
        use crate::link_state::{LinkState, CLOSED, EVENT_REFUSED, RECORD_UNREADABLE};
        let c = checks(Some(LinkState::down(EVENT_REFUSED, "57")));
        let w = find(&c, "hub-event-refused");
        assert_eq!(w.len(), 1);
        assert_eq!((w[0].status, w[0].detail.as_str()), (Status::Warn, "57"));
        for state in [None, Some(LinkState::Up), Some(LinkState::down(CLOSED, ""))] {
            assert!(find(&checks(state), "hub-event-refused").is_empty());
        }
        // F517906: a hub record this machine cannot read is a warning naming the file, and why.
        let c = checks(Some(LinkState::down(RECORD_UNREADABLE, "denied")));
        let w = find(&c, "hub-record-unreadable");
        assert_eq!(w.len(), 1);
        assert!(w[0].detail.ends_with(crate::hub_record::FILE));
        assert_eq!(w[0].args, [("reason", "denied".to_string())]);
        assert!(find(&c, "hub-event-refused").is_empty());
    }

    /// white/agent-73 (0.3.52): a hub record refused for an untrusted signer is a warning naming the device; none without one.
    #[test]
    fn a_hub_record_refused_for_an_untrusted_signer_is_a_warning() {
        assert!(find(&authority_of("record-none", "", ""), "hub-record-untrusted").is_empty());
        let d = tmp("record-untrusted");
        std::fs::write(
            d.join(crate::hub_record::UNTRUSTED_FILE),
            "hub.record_untrusted 1 1 web-860d 1700000000000\n",
        )
        .unwrap();
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        let c = authority(&d, &p, 1_000);
        let w = find(&c, "hub-record-untrusted");
        assert_eq!(w.len(), 1, "{c:?}");
        assert_eq!(
            (w[0].status, w[0].detail.as_str()),
            (Status::Warn, "web-860d")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-11955: a hub record refused because this machine cannot read its revocations file is a warning naming the file, never the
    /// untrusted-signer one (whose advice, trusting the device, would not help).
    #[test]
    fn a_hub_record_refused_for_an_unreadable_trust_file_is_a_warning_naming_the_file() {
        let d = tmp("record-trust-file");
        std::fs::write(
            d.join(crate::hub_record::UNTRUSTED_FILE),
            "device.trust_file_unreadable 1 1 web-860d 1700000000000\n",
        )
        .unwrap();
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        let c = authority(&d, &p, 1_000);
        assert!(find(&c, "hub-record-untrusted").is_empty(), "{c:?}");
        let w = find(&c, "hub-record-trust-file");
        assert_eq!(w.len(), 1, "{c:?}");
        assert_eq!(
            (w[0].status, w[0].detail.as_str()),
            (Status::Warn, crate::device_trust::REVOCATIONS_FILE)
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-2555: agents whose box holds an old counted notice the node noted are one warning naming them; none without a note.
    #[test]
    fn an_old_notice_left_in_a_box_is_a_warning_naming_the_agents() {
        assert!(find(&authority_of("left-none", "", ""), "notice-left-in-box").is_empty());
        let d = tmp("left-some");
        std::fs::write(
            d.join(crate::notice_box::FILE),
            "agent-24 1700000000000\nmac/agent-40 1700000001000\n",
        )
        .unwrap();
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        let c = authority(&d, &p, 1_000);
        let w = find(&c, "notice-left-in-box");
        assert_eq!(w.len(), 1, "{c:?}");
        assert_eq!(
            (w[0].status, w[0].detail.as_str()),
            (Status::Warn, "agent-24, mac/agent-40")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn doctor_names_only_recent_occupied_and_narrow_boxes_without_a_later_wake() {
        let d = tmp("occupied-box");
        std::fs::write(
            d.join(crate::mesh_notice::AUDIT_FILE),
            concat!(
                "1000 mesh_notice agent-old count=1 skipped reason=not_ready state=idle ready=no box=occupied\n",
                "390000 mesh_notice agent-blocked count=1 skipped reason=not_ready state=idle ready=no box=occupied\n",
                "390000 mesh_notice agent-woken count=1 skipped reason=not_ready state=idle ready=no box=occupied\n",
                "391000 mesh_notice agent-woken count=1 typed\n",
                "391000 mesh_notice agent-unknown count=1 skipped reason=not_ready state=idle ready=no\n",
                "1000 mesh_notice agent-old-narrow count=1 skipped reason=narrow\n",
                "390000 mesh_notice agent-narrow count=1 skipped reason=narrow\n",
                "390000 mesh_notice agent-widened count=1 skipped reason=narrow\n",
                "391000 mesh_notice agent-widened count=1 typed\n",
            ),
        )
        .unwrap();
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        let c = authority(&d, &p, 400_000);
        let warning = find(&c, "notice-box-occupied");
        assert_eq!(warning.len(), 1, "{c:?}");
        assert_eq!(
            (warning[0].status, warning[0].detail.as_str()),
            (Status::Warn, "agent-blocked")
        );
        let narrow = find(&c, "notice-box-narrow");
        assert_eq!(narrow.len(), 1, "{c:?}");
        assert_eq!(
            (narrow[0].status, narrow[0].detail.as_str()),
            (Status::Warn, "agent-narrow")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0147: the doctor says whether idle agents are told of waiting messages: off by default (Amendment C), on, or the kinds; a
    /// typo is off.
    #[test]
    fn the_notice_of_waiting_messages_is_shown() {
        for (name, policy, shown) in [
            ("tell-default", "", "off"),
            ("tell-on", "mesh.tell_idle = true\n", "on"),
            ("tell-off", "mesh.tell_idle = false\n", "off"),
            (
                "tell-kinds",
                "mesh.tell_idle = \"codex, claude-code\"\n",
                "claude-code, codex",
            ),
            ("tell-typo", "mesh.tell_idle = codex claude-code\n", "off"),
            // A word that is not true or false names a kind: it never widens, and the doctor shows it.
            ("tell-word", "mesh.tell_idle = flase\n", "flase"),
        ] {
            let c = authority_of(name, policy, "");
            let line = find(&c, "mesh-tell-idle");
            assert_eq!(line.len(), 1, "{c:?}");
            assert_eq!(
                (line[0].status, line[0].detail.as_str()),
                (Status::Ok, shown),
                "{policy}"
            );
        }
    }

    /// ADR-0167 Amendment A: the doctor says which terminal agents are woken without a per-run enrollment: by the leader's messages
    /// by default, any, or none (a typo too); nothing while `mesh.standby` is off, whose own line says so.
    #[test]
    fn the_wake_of_terminal_agents_is_shown_while_standby_is_allowed() {
        for (name, policy, id) in [
            ("wake-default", "", "mesh-wake-terminal-leader"),
            (
                "wake-any",
                "mesh.wake_terminal = any\n",
                "mesh-wake-terminal-any",
            ),
            (
                "wake-off",
                "mesh.wake_terminal = off\n",
                "mesh-wake-terminal-off",
            ),
            (
                "wake-typo",
                "mesh.wake_terminal = all\n",
                "mesh-wake-terminal-off",
            ),
        ] {
            let c = authority_of(name, policy, "");
            assert_eq!(find(&c, id).len(), 1, "{policy}: {c:?}");
        }
        let c = authority_of("wake-standby-off", "mesh.standby = off\n", "");
        assert!(
            c.iter().all(|c| !c.id.starts_with("mesh-wake-terminal")),
            "{c:?}"
        );
    }

    /// ADR-0167 Amendment D: the doctor says whether an agent at work hears of the others' messages, only where the line decides it.
    #[test]
    fn the_mention_of_other_agents_messages_is_shown_under_the_leader_line() {
        for (name, policy, shown) in [
            ("peer-default", "", &["mesh-peer-mail-on"][..]),
            (
                "peer-off",
                "mesh.peer_mail = off\n",
                &["mesh-peer-mail-off"],
            ),
            (
                "peer-typo",
                "mesh.peer_mail = yes\n",
                &["mesh-peer-mail-off"],
            ),
            ("peer-any", "mesh.wake_terminal = any\n", &[]),
            ("peer-none", "mesh.wake_terminal = off\n", &[]),
            ("peer-standby-off", "mesh.standby = off\n", &[]),
        ] {
            let c = authority_of(name, policy, "");
            let ids: Vec<_> = c
                .iter()
                .filter(|c| c.id.starts_with("mesh-peer-mail"))
                .map(|c| c.id)
                .collect();
            assert_eq!(ids, shown, "{policy}");
        }
    }

    /// t-6322 (ADR-0167 Amendment B): the doctor says whether an agent whose session ended by itself is resumed for mail (by the
    /// leader's messages by default, any, or none; a typo too), the latest such resume, and the agents a bound held back.
    #[test]
    fn the_resume_for_mail_is_shown_with_the_last_resume_and_the_held_agents() {
        for (name, policy, id) in [
            ("resume-default", "", "mesh-wake-resume-leader"),
            (
                "resume-any",
                "mesh.wake_resume = any\n",
                "mesh-wake-resume-any",
            ),
            (
                "resume-off",
                "mesh.wake_resume = off\n",
                "mesh-wake-resume-off",
            ),
            (
                "resume-typo",
                "mesh.wake_resume = all\n",
                "mesh-wake-resume-off",
            ),
        ] {
            let c = authority_of(name, policy, "");
            assert_eq!(find(&c, id).len(), 1, "{policy}: {c:?}");
            assert!(
                find(&c, "mesh-resume-last").is_empty() && find(&c, "mesh-resume-held").is_empty()
            );
        }
        let d = tmp("resume-record");
        let path = d.join(crate::mesh_notice::AUDIT_FILE);
        let now = 10 * 60 * 60 * 1000;
        crate::mesh_notice::audit_resume(
            &path,
            now - 5 * 60_000,
            &agora_core::AgentId::new("agent-8"),
            1,
            "resumed senders=1 fresh=0",
        );
        crate::mesh_notice::audit_resume(
            &path,
            now - 60_000,
            &agora_core::AgentId::new("agent-9"),
            1,
            "skipped reason=resume_budget",
        );
        let p = crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE));
        let c = authority(&d, &p, now);
        let last = find(&c, "mesh-resume-last");
        assert_eq!((last.len(), last[0].detail.as_str()), (1, "agent-8"));
        assert_eq!(last[0].args, vec![("minutes", "5".to_string())]);
        let held = find(&c, "mesh-resume-held");
        assert_eq!(
            (held[0].status, held[0].detail.as_str()),
            (Status::Warn, "agent-9")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn showing_secret_files_is_warned_about_only_when_on() {
        assert!(find(&authority_of("secret-default", "", ""), "show-secret").is_empty());
        for off in [
            "files.show_secret = false\n",
            "files.show_secret = yes\n",
            "files.show_secret = TRUE\n",
        ] {
            let c = authority_of("secret-off", off, "");
            assert!(find(&c, "show-secret").is_empty(), "{off}");
        }
        let c = authority_of("secret-on", "files.show_secret = true\n", "");
        assert_eq!(find(&c, "show-secret")[0].status, Status::Warn);
    }

    #[test]
    fn without_a_policy_the_routed_commands_are_said_to_need_no_signature() {
        let c = authority_of("authority-default", "", "");
        let none = find(&c, "signed-commands-none");
        assert_eq!(none.len(), 1, "{c:?}");
        assert_eq!(none[0].status, Status::Warn);
        assert!(none[0].detail.ends_with("policy"), "{}", none[0].detail);
        assert_eq!(find(&c, "devices-none")[0].status, Status::Warn);
        assert_eq!(find(&c, "skip-permissions")[0].detail, "allow");
        assert!(find(&c, "policy-problems").is_empty());
    }

    #[test]
    fn a_signed_commands_line_is_listed_as_the_node_applies_it() {
        let c = authority_of(
            "authority-listed",
            "signed_commands = agent.start, terminal.*\nskip_permissions = confined_only\n",
            &format!("laptop {}\n", key(1)),
        );
        let s = find(&c, "signed-commands");
        assert_eq!(s[0].status, Status::Ok);
        // ADR-0041 Amendment A: `terminal.*` gates the typing class, which is spelled out.
        assert_eq!(
            s[0].detail,
            "agent.start, terminal.*, agent.prompt, task.dispatch, agent.attach"
        );
        let d = find(&c, "devices");
        assert_eq!(
            (d[0].detail.as_str(), d[0].args.clone()),
            ("1", vec![("unlimited", "1".to_string())])
        );
        assert_eq!(find(&c, "skip-permissions")[0].detail, "confined_only");
    }

    /// ADR-0028 Amendment A: the owner is told whether single approvals must name the words read, and how to require it.
    #[test]
    fn whether_single_approvals_must_name_the_words_is_said() {
        let said = |tag: &str, policy: &str| {
            let c = authority_of(tag, policy, &format!("laptop {}\n", key(1)));
            let ok = find(&c, "signed-detail").len();
            let warn = find(&c, "signed-detail-optional")
                .first()
                .map(|w| (w.status, w.detail.ends_with(crate::daemon::POLICY_FILE)));
            (ok, warn)
        };
        assert_eq!(
            said("detail-required", "approvals.signed_detail = required\n"),
            (1, None)
        );
        assert_eq!(
            said("detail-default", "skip_permissions = allow\n"),
            (0, Some((Status::Warn, true)))
        );
        assert_eq!(
            said("detail-optional", "approvals.signed_detail = optional\n"),
            (0, Some((Status::Warn, true)))
        );
    }

    /// ADR-0041 Amendment A: a line that gates any form of typing into a terminal agent gates all three, and doctor shows all three; no
    /// warning about a gap is left (there is none).
    #[test]
    fn the_typing_class_is_shown_whole_and_no_gap_is_warned_about() {
        let shown = |tag: &str, policy: &str| {
            let c = authority_of(tag, policy, &format!("laptop {}\n", key(1)));
            assert!(find(&c, "signed-commands-typing-gap").is_empty());
            find(&c, "signed-commands")
                .first()
                .map(|w| w.detail.clone())
        };
        assert_eq!(
            shown(
                "class-old",
                "signed_commands = agent.start, terminal.input, files.write\n"
            )
            .as_deref(),
            Some("agent.start, terminal.input, files.write, agent.prompt, task.dispatch, agent.attach")
        );
        assert_eq!(
            shown("class-star", "signed_commands = agent.prompt, terminal.*\n").as_deref(),
            Some("agent.prompt, terminal.*, task.dispatch, agent.attach")
        );
        assert_eq!(
            shown("class-none", "signed_commands = agent.start, files.write\n").as_deref(),
            Some("agent.start, files.write")
        );
        assert_eq!(
            shown("class-all", "signed_commands = *\n").as_deref(),
            Some("*")
        );
    }

    /// ADR-0041 Amendment B, A2 (t-3740): whether typing asks each time is said, as `agora node typing` set it; with nothing gated the
    /// `signed-commands-none` note says it already.
    #[test]
    fn whether_typing_asks_each_time_is_said() {
        let typing = |tag: &str, policy: &str| {
            let c = authority_of(tag, policy, &format!("laptop {}\n", key(1)));
            c.iter()
                .filter(|c| c.id.starts_with("typing-"))
                .map(|c| (c.id, c.status))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            typing("typing-asks", "signed_commands = agent.prompt\n"),
            [("typing-asks", Status::Ok)]
        );
        assert_eq!(
            typing(
                "typing-free",
                "signed_commands = agent.start, files.write\n"
            ),
            [("typing-never-asks", Status::Warn)]
        );
        assert_eq!(
            typing(
                "typing-team",
                "device.phone.projects = web\nsigned_commands = files.write\n"
            ),
            [("typing-team-asks", Status::Ok)]
        );
        assert!(typing("typing-none", "mesh.remote = true\n").is_empty());
        // The step after t-3740: a `signed_commands` line the node cannot read keeps typing asking (with everything that changes
        // something), and its own warning names the file to fix.
        assert_eq!(
            typing("typing-unread", "signed_commands agent.start\n"),
            [("typing-asks", Status::Ok)]
        );
        let c = authority_of(
            "typing-unread-line",
            "signed_commands agent.start\n",
            &format!("laptop {}\n", key(1)),
        );
        let unread = c
            .iter()
            .find(|c| c.id == "signed-commands-unparseable")
            .expect("the broken line is said");
        assert_eq!(unread.status, Status::Warn);
        assert!(unread.detail.ends_with("policy"), "{}", unread.detail);
        // A value it cannot take (agora-ac's F1) is warned of the same way.
        let c = authority_of(
            "typing-unread-value",
            "signed_commands = terminal.input; files.write\n",
            &format!("laptop {}\n", key(1)),
        );
        assert!(
            c.iter()
                .any(|c| c.id == "signed-commands-unparseable" && c.status == Status::Warn),
            "a value the node cannot take is said"
        );
    }

    /// agora-ac's N2 on the unreadable-policy step: a misspelled `signed_commands` key is only a line not understood, so nothing is
    /// gated while the owner meant some commands to be. The doctor names such a key as a likely typo; the right key, a line without
    /// `=` (its own warning) and other keys are not named.
    #[test]
    fn a_misspelled_signed_commands_key_is_named() {
        let named = |name: &str, policy: &str| -> Vec<String> {
            authority_of(name, policy, &format!("laptop {}\n", key(1)))
                .into_iter()
                .filter(|c| c.id == "signed-commands-misspelled")
                .inspect(|c| assert_eq!(c.status, Status::Warn))
                .map(|c| c.detail)
                .collect()
        };
        for line in [
            "signed_command = files.write",
            "Signed_Commands = files.write",
            "signed-commands = files.write",
            "signedcommands = agent.stop",
            "sign_commands = agent.stop",
        ] {
            assert_eq!(
                named("misspelled", &format!("{line}\n")),
                [line
                    .split('=')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string()],
                "{line}"
            );
        }
        assert!(named("misspelled-right", "signed_commands = files.write\n").is_empty());
        assert!(named("misspelled-no-eq", "signed_commands files.write\n").is_empty());
        assert!(named("misspelled-other", "skip_permissions = maybe\n").is_empty());
        assert!(named("misspelled-none", "").is_empty());
    }

    #[test]
    fn a_limited_device_turns_on_the_team_default_and_is_not_counted_as_unlimited() {
        let c = authority_of(
            "authority-team",
            "device.phone.projects = web\n",
            &format!("laptop {}\nphone {}\n", key(1), key(2)),
        );
        let t = find(&c, "signed-commands-team");
        assert_eq!(t.len(), 1, "{c:?}");
        assert_eq!(
            t[0].detail,
            crate::grants::SignedCommands::team_default()
                .shown()
                .join(", ")
        );
        let d = find(&c, "devices");
        assert_eq!(d[0].detail, "2");
        assert_eq!(d[0].args, vec![("unlimited", "1".to_string())]);
    }

    #[test]
    fn an_expired_device_is_not_counted_and_a_misread_policy_is_a_note() {
        let c = authority_of(
            "authority-expired",
            "skip_permission = forbid\n",
            &format!(
                "laptop {} expires=500\nphone {} expires=5000\n",
                key(1),
                key(2)
            ),
        );
        // At 1 000 ms the laptop's trust has ended and the phone's has not.
        assert_eq!(find(&c, "devices")[0].detail, "1", "{c:?}");
        let p = find(&c, "policy-problems");
        assert_eq!((p[0].status, p[0].detail.as_str()), (Status::Warn, "1"));
        assert_eq!(p[0].args, [("lines", "1 skip_permission".to_string())]);
        // Comments and empty lines count, values are never said, and the rest past five is a number.
        let many = authority_of(
            "authority-lines",
            "# mine\n\na = secret\nb c\nd = 1\ne = 1\nf = 1\ng = 1\nh = 1\n",
            "",
        );
        let p = find(&many, "policy-problems");
        assert_eq!(p[0].detail, "7");
        assert_eq!(
            p[0].args,
            [("lines", "3 a, 4, 5 d, 6 e, 7 f, +2".to_string())]
        );
        // An unreadable line forbids skipping permissions; the doctor says what the node does.
        assert_eq!(find(&c, "skip-permissions")[0].detail, "forbid");
    }

    /// t-12464: "start it again" alone would send the person in a circle while the keeper is too old.
    #[test]
    fn a_host_run_lost_under_an_old_keeper_is_said_with_the_keeper() {
        let ids_with = |keeper: Option<&'static str>, beside: &str| {
            let mut checks = vec![check("mesh-host-restarted", Status::Warn, "agent-7")];
            checks.extend(keeper.map(|id| {
                let mut c = check(id, Status::Warn, "8");
                c.args.push(("beside", beside.to_string()));
                c
            }));
            say_keeper_first(&mut checks);
            (checks[0].id, checks[0].detail.clone())
        };
        let ids = |keeper| ids_with(keeper, "no");
        assert_eq!(ids(None), ("mesh-host-restarted", "agent-7".into()));
        for keeper in ["holder-no-tokens", "holder-link-legacy"] {
            assert_eq!(
                ids(Some(keeper)),
                ("mesh-host-restarted-keeper", "agent-7".into())
            );
            // A new start gets a keeper of this version beside the old one: starting it again is the whole answer.
            assert_eq!(
                ids_with(Some(keeper), "yes"),
                ("mesh-host-restarted", "agent-7".into())
            );
        }
    }

    #[test]
    fn a_v3_holder_is_legacy_once_a_loaded_kind_takes_its_login_by_descriptor() {
        let d = tmp("descriptor-logins");
        let m = d.join("m");
        std::fs::create_dir_all(&m).unwrap();
        // Claude Code's shipped manifest passes its API key on a descriptor.
        assert_eq!(
            descriptor_logins_in_use(&crate::manifests::read_all(&m, None)),
            agora_platform::PASSES_DESCRIPTORS
        );
        // A folder file of the same kind replaces it whole: without the field, no kind uses a descriptor.
        std::fs::write(
            m.join("claude-code.toml"),
            "kind = \"claude-code\"\ndisplay_name = \"C\"\nversion = \"9999\"\nmin_engine = 4\n[process]\nlaunch = [\"claude\"]\n\
             [accounts]\ncredential_env = [\"ANTHROPIC_API_KEY\"]\n",
        )
        .unwrap();
        assert!(!descriptor_logins_in_use(&crate::manifests::read_all(
            &m, None
        )));
        std::fs::write(
            m.join("fdkind.toml"),
            "kind = \"fdkind\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 25\n[process]\nlaunch = [\"fdkind\"]\n\
             [accounts]\ncredential_env = [\"FD_KEY\"]\ncredential_fd_env = { FD_KEY = \"FD_KEY_FD\" }\n",
        )
        .unwrap();
        assert_eq!(
            descriptor_logins_in_use(&crate::manifests::read_all(&m, None)),
            agora_platform::PASSES_DESCRIPTORS
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-6741: with both of Claude Code's logins listed and stored, doctor says which one an agent gets on the pipe (its API key, what
    /// Claude Code takes when it has both, whatever the order listed) and that the other is set nowhere; with one listed, nothing.
    #[test]
    fn two_descriptor_logins_listed_say_which_one_the_agent_gets() {
        let d = tmp("credential-one-pipe");
        let m = d.join("m");
        std::fs::create_dir_all(&m).unwrap();
        let store = crate::credentials::SecretStore::in_data(&d);
        for (n, v) in [
            ("ANTHROPIC_API_KEY", "sk-hidden-1"),
            ("CLAUDE_CODE_OAUTH_TOKEN", "tok-hidden-2"),
        ] {
            store
                .set(n, &crate::credentials::Secret::new(v).unwrap())
                .unwrap();
        }
        let checks = |line: &str| {
            std::fs::write(d.join("policy"), line).unwrap();
            let policy = crate::daemon::read_policy(&d.join("policy"));
            credential_checks(&m, &store, &policy, false, |_| None)
        };
        // Listed OAuth first: Claude Code still gets its API key on the pipe (`credential_fd_first`, what it takes when it has both).
        let c = checks("credentials.claude-code = CLAUDE_CODE_OAUTH_TOKEN, ANTHROPIC_API_KEY\n");
        let one = c.iter().find(|c| c.id == "credential-one-pipe");
        if agora_platform::PASSES_DESCRIPTORS {
            let one = one.unwrap_or_else(|| panic!("{c:?}"));
            assert_eq!(one.detail, "claude-code");
            assert!(
                one.args
                    .contains(&("name", "ANTHROPIC_API_KEY".to_string())),
                "{one:?}"
            );
            assert!(
                one.args
                    .contains(&("names", "CLAUDE_CODE_OAUTH_TOKEN".to_string())),
                "{one:?}"
            );
            assert!(!format!("{c:?}").contains("hidden"), "never a value: {c:?}");
        } else {
            assert!(one.is_none(), "{c:?}");
        }
        let c = checks("credentials.claude-code = CLAUDE_CODE_OAUTH_TOKEN\n");
        assert!(!c.iter().any(|c| c.id == "credential-one-pipe"), "{c:?}");
        let _ = std::fs::remove_dir_all(d);
    }

    /// agent-204 (t-5251): a person's own manifest that drops `credential_fd_env` from a shipped kind is said in words, not silent.
    #[test]
    fn a_folder_manifest_that_drops_the_descriptor_login_is_named() {
        let d = tmp("credential-environment");
        let m = d.join("m");
        std::fs::create_dir_all(&m).unwrap();
        let store = crate::credentials::SecretStore::in_data(&d);
        store
            .set(
                "ANTHROPIC_API_KEY",
                &crate::credentials::Secret::new("sk-hidden-456").unwrap(),
            )
            .unwrap();
        std::fs::write(
            d.join("policy"),
            "credentials.claude-code = ANTHROPIC_API_KEY\n",
        )
        .unwrap();
        let policy = crate::daemon::read_policy(&d.join("policy"));
        let named = |c: &[Check]| {
            c.iter()
                .any(|c| c.id == "credential-environment" && c.detail == "claude-code")
        };
        // The shipped manifest takes it on a descriptor: nothing to say.
        let c = credential_checks(&m, &store, &policy, false, |_| None);
        assert!(c.iter().any(|c| c.id == "credential"), "{c:?}");
        assert!(!named(&c), "{c:?}");
        // A folder file of the kind without the field: the key goes in the environment, and the check says so (names only).
        std::fs::write(
            m.join("claude-code.toml"),
            "kind = \"claude-code\"\ndisplay_name = \"C\"\nversion = \"9999\"\nmin_engine = 4\n[process]\nlaunch = [\"claude\"]\n\
             [accounts]\ncredential_env = [\"ANTHROPIC_API_KEY\"]\n",
        )
        .unwrap();
        let c = credential_checks(&m, &store, &policy, false, |_| None);
        assert_eq!(named(&c), agora_platform::PASSES_DESCRIPTORS, "{c:?}");
        if let Some(e) = c.iter().find(|c| c.id == "credential-environment") {
            assert_eq!(e.status, Status::Warn);
            assert!(e.args.contains(&("names", "ANTHROPIC_API_KEY".to_string())));
        }
        assert!(!format!("{c:?}").contains("sk-hidden-456"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn credentials_are_reported_by_name_for_the_kinds_that_declare_them() {
        let d = tmp("credentials");
        let store = crate::credentials::SecretStore::in_data(&d);
        let no_env = |_: &str| None;
        let policy = |text: &str| {
            std::fs::write(d.join("policy"), text).unwrap();
            crate::daemon::read_policy(&d.join("policy"))
        };
        let kind =
            |c: &[Check], id: &str, kind: &str| c.iter().any(|c| c.id == id && c.detail == kind);
        // Nothing stored, nothing in the environment: a warning where confined, a note otherwise; only declared kinds appear.
        let c = credential_checks(&d.join("m"), &store, &policy(""), true, no_env);
        assert!(kind(&c, "credential-none", "claude-code") && kind(&c, "credential-none", "codex"));
        assert!(!c.iter().any(|c| c.detail == "wrongstack"));
        assert!(c.iter().all(|c| c.status == Status::Warn));
        let c = credential_checks(&d.join("m"), &store, &policy(""), false, no_env);
        assert!(c.iter().all(|c| c.status == Status::Ok));
        // The suggestion is the first declared name.
        let first = find(&c, "credential-none");
        let cc = first.iter().find(|c| c.detail == "claude-code").unwrap();
        assert!(cc
            .args
            .contains(&("name", "CLAUDE_CODE_OAUTH_TOKEN".to_string())));
        // A stored file that does not read back as a value is no credential: the node would pass nothing.
        std::fs::create_dir_all(store.dir()).unwrap();
        std::fs::write(store.dir().join("CLAUDE_CODE_OAUTH_TOKEN"), "two\nlines").unwrap();
        let c = credential_checks(
            &d.join("m"),
            &store,
            &policy("credentials.claude-code = CLAUDE_CODE_OAUTH_TOKEN\n"),
            true,
            no_env,
        );
        assert!(kind(&c, "credential-none", "claude-code"), "{c:?}");
        assert!(!kind(&c, "credential", "claude-code"));
        // A stored value with no policy line is named, not passed; with the line it is given. Names only, in every field.
        store
            .set(
                "CLAUDE_CODE_OAUTH_TOKEN",
                &crate::credentials::Secret::new("sk-hidden-123").unwrap(),
            )
            .unwrap();
        let c = credential_checks(&d.join("m"), &store, &policy(""), true, no_env);
        assert!(kind(&c, "credential-unlisted", "claude-code"));
        let c = credential_checks(
            &d.join("m"),
            &store,
            &policy("credentials.claude-code = CLAUDE_CODE_OAUTH_TOKEN\ncredentials.codex = NOT_DECLARED\n"),
            true,
            no_env,
        );
        assert!(kind(&c, "credential", "claude-code"));
        assert!(kind(&c, "credential-refused", "codex"));
        let shown = format!("{c:?}");
        assert!(!shown.contains("sk-hidden-123"), "{shown}");
        // The node's own environment counts as a source.
        let c = credential_checks(
            &d.join("m"),
            &store,
            &policy("credentials.codex = OPENAI_API_KEY\n"),
            true,
            |n| (n == "OPENAI_API_KEY").then(|| "x".to_string()),
        );
        assert!(kind(&c, "credential", "codex"));
        // A malformed line is named and passes nothing.
        let c = credential_checks(
            &d.join("m"),
            &store,
            &policy("credentials.codex = A=1\n"),
            true,
            no_env,
        );
        assert!(kind(&c, "credential-malformed", "codex"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0117 Amendment A: what doctor says about the signed detection-rule list: nothing with the policy off, the days left, and a
    /// warning naming why one is not used (the record's path when the record is the reason). Never a failure.
    #[test]
    fn the_rule_list_is_named_only_under_the_policy_and_never_fails() {
        use crate::manifests::rule_updates::Kept;
        use agora_adapters::agent_install::{Code, InstallError, LIST_STATE_UNREADABLE};
        let home = PathBuf::from("/agora-home");
        let day = 24 * 60 * 60 * 1000;
        let refused = |d: &str| {
            Kept::Refused(InstallError {
                code: Code::IndexInvalid,
                detail: d.into(),
            })
        };
        assert!(rule_list_checks(&Kept::Off, &home, 0).is_empty());
        let none = rule_list_checks(&Kept::NoList, &home, 0);
        assert_eq!(
            (none[0].id, none[0].status),
            ("rules-list-none", Status::Ok)
        );
        let list = Kept::List(agora_adapters::rules_update::RulesList {
            version: 1,
            expires_ms: 40 * day,
            entries: Vec::new(),
        });
        let ok = rule_list_checks(&list, &home, 10 * day);
        assert_eq!((ok[0].id, ok[0].detail.as_str()), ("rules-list", "30"));
        let expired = rule_list_checks(&refused("expired"), &home, 0);
        assert_eq!(expired[0].id, "rules-list-expired");
        for d in ["rollback", LIST_STATE_UNREADABLE] {
            let r = rule_list_checks(&refused(d), &home, 0);
            assert_eq!((r[0].id, r[0].detail.as_str()), ("rules-list-record", d));
            assert_eq!(
                r[0].args,
                vec![(
                    "path",
                    agora_adapters::agent_install::rules_list_state_path(&home)
                        .display()
                        .to_string()
                )]
            );
        }
        let r = rule_list_checks(&refused("release_key"), &home, 0);
        assert_eq!(
            (r[0].id, r[0].detail.as_str()),
            ("rules-list-refused", "release_key")
        );
        for kept in [Kept::NoList, list, refused("signature")] {
            assert!(healthy(&rule_list_checks(&kept, &home, 0)));
        }
    }
    /// The folder for temporary files on a file system of its own: a note under 200 MB, whatever its size, and none where the disk of a
    /// folder of Agora's is the same one.
    #[test]
    fn a_nearly_full_temp_folder_of_its_own_is_said() {
        const MIB: u64 = 1024 * 1024;
        let (temp, data) = (Path::new("/tmp"), Path::new("/home/u/.agora/data"));
        let memory = |p: &Path| (p != temp).then(|| ("/".to_string(), 1000 * MIB, MIB));
        let one = |_: &Path| Some(("/".to_string(), 1000 * MIB, MIB));
        let said = |free: Option<u64>| temp_check(temp, &[data], memory, |_: &Path| free);
        assert!(said(Some(200 * MIB)).is_none());
        assert!(said(None).is_none());
        let low = said(Some(200 * MIB - 1)).unwrap();
        assert_eq!((low.id, low.status), ("temp-low", Status::Warn));
        assert_eq!(low.detail, "/tmp");
        assert_eq!(low.args, [("free", "199".to_string())]);
        assert_eq!(said(Some(0)).unwrap().args, [("free", "0".to_string())]);
        assert!(temp_check(temp, &[data], one, |_: &Path| Some(0)).is_none());
    }

    /// t-8085: a disk under 10% or under 5 GiB free is named, with its folder and what is left; a roomy one, an exact boundary, two
    /// folders on one disk and an unreadable disk are not.
    #[test]
    fn a_low_disk_is_noted_once_with_its_folder_and_what_is_free() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let disk = |mount: &'static str, total: u64, free: u64| {
            move |_: &Path| Some((mount.to_string(), total, free))
        };
        let a = Path::new("/data/a");
        let b = Path::new("/data/b");
        // Control: plenty of room (40%), and exactly 10% and exactly 5 GiB are not "under".
        assert!(disk_checks(&[a], disk("/", 1000 * GIB, 400 * GIB), |_: &Path| false).is_empty());
        assert!(
            disk_checks(&[a], disk("/", 1000 * GIB, 100 * GIB), |_: &Path| false).is_empty(),
            "exactly 10%"
        );
        assert!(
            disk_checks(&[a], disk("/", 20 * GIB, 5 * GIB), |_: &Path| false).is_empty(),
            "exactly 5 GiB"
        );
        // Under 10% of a big disk.
        let low = disk_checks(&[a], disk("/", 1000 * GIB, 40 * GIB), |_: &Path| false);
        assert_eq!(low.len(), 1);
        assert_eq!((low[0].id, low[0].status), ("disk-low", Status::Warn));
        assert_eq!(low[0].detail, "/data/a");
        assert_eq!(
            low[0].args,
            vec![("free", "40.0".to_string()), ("percent", "4".to_string())]
        );
        // Under 5 GiB of a small disk, though 20% of it.
        let small = disk_checks(&[a], disk("/", 20 * GIB, 4 * GIB + GIB / 2), |_: &Path| {
            false
        });
        assert_eq!(small[0].args[0], ("free", "4.5".to_string()));
        let tiny = disk_checks(&[a], disk("/", 20 * GIB, GIB / 4), |_: &Path| false);
        assert_eq!(
            tiny[0].args[0],
            ("free", "0.25".to_string()),
            "under 1 GB: two decimals"
        );
        // Two folders on one disk: one note, for the first; on two disks: two.
        assert_eq!(
            disk_checks(&[a, b], disk("/", 1000 * GIB, GIB), |_: &Path| false).len(),
            1
        );
        let two = |p: &Path| Some((p.display().to_string(), 1000 * GIB, GIB));
        assert_eq!(disk_checks(&[a, b], two, |_: &Path| false).len(), 2);
        // A disk that cannot be read, or reports no size, gives no note.
        assert!(disk_checks(&[a], |_: &Path| None, |_: &Path| false).is_empty());
        assert!(disk_checks(&[a], disk("/", 0, 0), |_: &Path| false).is_empty());
        // t-13343: a full one is a failure, also on a file system whose room is not read, and before the low one on the same disk.
        let b_full = |f: &Path| f == b;
        let line = |c: &Check| (c.id, c.status, c.detail.clone());
        let failure = vec![("disk-low", Status::Fail, b.display().to_string())];
        for space in [Some(("/".to_string(), 1000 * GIB, GIB)), None] {
            let found = disk_checks(&[a, b], |_: &Path| space.clone(), b_full);
            assert_eq!(found.iter().map(line).collect::<Vec<_>>(), failure);
        }
    }
}
