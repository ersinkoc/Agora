//! `agora service install|remove|status`: start this machine's Agora when the user logs in (ADR-0062 item 6).
//!
//! One service per role the machine runs (`machine.toml`: the hub, the node), each running that role's supervisor in the foreground
//! (`agora supervise <role> --home <folder> --log`): the supervisor restarts the role and writes its log, the system only starts it at
//! login (and, where it can tell a signal from an exit, starts a supervisor that a signal killed again). Registration is per user,
//! never with administrator rights; the per-system code is in `agora_platform` (`service_install`, `service_remove`,
//! `service_status`). Before registering, the command says what it registers.
//!
//! `install` is idempotent: a role whose service is registered already is left as it is, and the command says so (a unit Agora wrote that a newer Agora would write differently is rewritten and reloaded, never restarted). It starts the role
//! now only when nothing holds it already. `remove` acts only on a registered service: it stops the role through its lock whoever
//! started it (the service, `agora`, or a supervisor started by hand), exactly as `agora down` does, and then unregisters the service.
//! Without a registered service it changes nothing (a role started by hand is stopped with `agora down`).
//!
//! One user has one login service per role, whatever Agora folder it starts. When that is another folder than this command's
//! (`AGORA_HOME`), `status` names it, `install` changes nothing and says how to replace it, and `remove` names it and leaves the role
//! that runs in this folder alone (Linux and macOS; a Windows task's folder is not read yet).

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use agora_i18n::{key, Arg};
use agora_platform::{ServiceProblem, ServiceRefusal, ServiceSpec, ServiceState};

use crate::frontdoor::{self, Machine, Role};
use crate::{home, Say};

/// The service names start with the binary's own name (`agora-node`): the one place the product name comes from here.
const NAME_PREFIX: &str = env!("CARGO_BIN_NAME");

/// Whether a login service of either role is registered on this machine (any answer the system could not give counts as no).
pub(crate) fn any_registered() -> bool {
    [Role::Hub, Role::Node, Role::Standby].into_iter().any(|r| {
        matches!(
            agora_platform::service_status(&service_name(r)),
            Ok(ServiceState::Installed { .. })
        )
    })
}

/// Whether a login service that starts this Agora folder (`h`) is registered for either role.
pub(crate) fn registered_here(h: &Path) -> bool {
    [Role::Hub, Role::Node, Role::Standby].into_iter().any(|r| {
        let name = service_name(r);
        matches!(
            agora_platform::service_status(&name),
            Ok(ServiceState::Installed { .. })
        ) && matches!(agora_platform::service_foreign(&name), Ok(None))
            && other_folder(h, &name).is_none()
    })
}

/// Whose the hub's login service is, for a machine that may run the hub of the folder `h`.
pub(crate) enum HubService {
    /// None, this folder's own, or the system did not say.
    Free,
    /// Agora's, for this other folder.
    OtherFolder(std::path::PathBuf),
    /// Not written by Agora: its file.
    Foreign(std::path::PathBuf),
}

/// [`HubService`], without a word. Only reads.
pub(crate) fn hub_service(h: &Path) -> HubService {
    let name = service_name(Role::Hub);
    if !matches!(
        agora_platform::service_status(&name),
        Ok(ServiceState::Installed { .. })
    ) {
        return HubService::Free;
    }
    if let Ok(Some(path)) = agora_platform::service_foreign(&name) {
        return HubService::Foreign(path);
    }
    other_folder(h, &name).map_or(HubService::Free, HubService::OtherFolder)
}

/// What is registered to start at login for the roles this machine runs (F519301).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AtLogin {
    /// Nothing for any of its roles.
    Unset,
    /// Each of its roles has an entry that is on.
    Set,
    /// An entry is there, but one is missing for a role, turned off, or starts another Agora folder: the person's own arrangement.
    Partly,
    /// The system could not say.
    Unknown,
}

fn at_login_of(states: impl IntoIterator<Item = std::io::Result<ServiceState>>) -> AtLogin {
    let (mut on, mut off, mut none) = (0, 0, 0);
    for s in states {
        match s {
            Ok(ServiceState::Installed { enabled: true }) => on += 1,
            Ok(ServiceState::Installed { enabled: false }) => off += 1,
            Ok(ServiceState::NotInstalled) => none += 1,
            Err(_) => return AtLogin::Unknown,
        }
    }
    match (on, off, none) {
        (0, 0, 0) => AtLogin::Unknown,
        (0, 0, _) => AtLogin::Unset,
        (_, 0, 0) => AtLogin::Set,
        _ => AtLogin::Partly,
    }
}

/// [`AtLogin`] for `m`'s roles in the Agora folder `h`. Only reads; nothing is registered.
pub(crate) fn at_login(h: &Path, m: &Machine) -> AtLogin {
    at_login_of(roles(m).into_iter().map(|r| {
        let name = service_name(r);
        match agora_platform::service_status(&name)? {
            // It starts, but not this folder's Agora.
            ServiceState::Installed { .. } if other_folder(h, &name).is_some() => {
                Ok(ServiceState::Installed { enabled: false })
            }
            state => Ok(state),
        }
    }))
}

/// Says which of `m`'s registered login services are not Agora's own or start another Agora folder. They are left as they are.
pub(crate) fn name_others(say: &Say, h: &Path, m: &Machine) {
    for role in roles(m) {
        let name = service_name(role);
        if !matches!(
            agora_platform::service_status(&name),
            Ok(ServiceState::Installed { .. })
        ) || !mine(say, &name)
        {
            continue;
        }
        if let Some(folder) = other_folder(h, &name) {
            say.err(
                key!("service-already-other-folder"),
                &folders(role.label(say).into(), &name, &folder, h),
            );
        }
    }
}

/// `agora status`: the sentence for a role without a login service of Agora's that is on; `None` when it has one or the system could
/// not say. Something else (a system unit, a container) may start it, so it never says that nothing does.
pub(crate) fn not_at_login_line(say: &Say, h: &Path, role: Role) -> Option<String> {
    let name = service_name(role);
    let state = agora_platform::service_status(&name).ok()?;
    if matches!(state, ServiceState::Installed { .. }) {
        if let Some(folder) = other_folder(h, &name) {
            return Some(say.text(
                key!("status-login-other-folder"),
                &folders(role.label(say).into(), &name, &folder, h),
            ));
        }
    }
    not_at_login_text(say, role, &name, state)
}

fn not_at_login_text(say: &Say, role: Role, name: &str, state: ServiceState) -> Option<String> {
    let key = match state {
        ServiceState::Installed { enabled: true } => return None,
        ServiceState::Installed { enabled: false } => key!("service-status-disabled"),
        ServiceState::NotInstalled => key!("status-login-none"),
    };
    Some(say.text(
        key,
        &[("role", role.label(say).into()), ("name", name.into())],
    ))
}

/// `agora doctor`: whether this machine's Agora comes back at login. Nothing where the system could not say.
pub(crate) fn doctor_checks(at: AtLogin) -> Vec<agora_node::doctor::Check> {
    use agora_node::doctor::{Check, Status};
    let (id, status) = match at {
        AtLogin::Set => ("login-start", Status::Ok),
        AtLogin::Unset => ("login-start-none", Status::Warn),
        AtLogin::Partly => ("login-start-partly", Status::Warn),
        AtLogin::Unknown => return Vec::new(),
    };
    vec![Check {
        id,
        status,
        detail: String::new(),
        args: Vec::new(),
    }]
}

/// `agora doctor`: each of `services` ([`registered_programs`]) that runs another program file than `own`. Only where the system says
/// which program an entry runs (Linux); one it does not say is not named.
pub(crate) fn other_program_checks(
    services: &[(String, Option<std::path::PathBuf>)],
    own: &Path,
) -> Vec<agora_node::doctor::Check> {
    let ours = crate::confinementcmd::services_running(services, own);
    services
        .iter()
        .filter(|(name, _)| !ours.contains(name))
        .filter_map(|(name, program)| {
            Some(agora_node::doctor::Check {
                id: "login-start-program",
                status: agora_node::doctor::Status::Warn,
                detail: name.clone(),
                args: vec![("program", program.as_ref()?.display().to_string())],
            })
        })
        .collect()
}

/// t-6046: each registered login service of the three roles, with the program its registration runs when this system says
/// (`agora_platform::service_program`): the hub first and the standby last.
pub(crate) fn registered_programs() -> Vec<(String, Option<std::path::PathBuf>)> {
    [Role::Hub, Role::Node, Role::Standby]
        .into_iter()
        .map(service_name)
        .filter(|n| {
            matches!(
                agora_platform::service_status(n),
                Ok(ServiceState::Installed { .. })
            )
        })
        .map(|n| {
            let program = agora_platform::service_program(&n);
            (n, program)
        })
        .collect()
}

pub(crate) fn service_name(role: Role) -> String {
    format!("{NAME_PREFIX}-{}", role.name())
}

/// The roles this machine runs, the hub first and the standby last.
fn roles(m: &Machine) -> Vec<Role> {
    [Role::Hub, Role::Node, Role::Standby]
        .into_iter()
        .filter(|r| m.has(r.name()))
        .collect()
}

fn spec(say: &Say, h: &Path, role: Role) -> std::io::Result<ServiceSpec> {
    // The service runs from no particular folder: a relative Agora folder would name another one there.
    let h = &std::path::absolute(h)?;
    // One spelling of the folder in the whole unit: its real path, as `WorkingDirectory=` is written (systemd reads it only in its
    // plain form), so `--home` names the same folder the same way, also when it is reached through a link. As given when it cannot
    // be read.
    let h = &agora_platform::canonicalize_plain(h).unwrap_or_else(|_| h.clone());
    let program = agora_platform::own_program()?;
    let args: Vec<OsString> = vec![
        "supervise".into(),
        role.name().into(),
        "--home".into(),
        h.as_os_str().to_owned(),
        "--log".into(),
    ];
    // Until the login environment is captured (ADR-0062 item 5), the role gets this shell's PATH on Linux and macOS, so the agents it
    // finds are the ones this shell finds. Windows ignores it: a logon task runs with the user's login environment.
    let env = std::env::var_os("PATH")
        .map(|p| vec![("PATH".to_string(), p)])
        .unwrap_or_default();
    Ok(ServiceSpec {
        name: service_name(role),
        description: say.text(
            key!("service-description"),
            &[("role", role.label(say).into())],
        ),
        program,
        args,
        env,
        work_dir: h.to_path_buf(),
        restart_supervisor_on_failure: true,
        // The node's agents run in the terminal holder, which must outlive a stop or restart of the unit (ADR-0079); the hub has no
        // such children, and keeps the whole control group ending with it.
        keep_children_on_stop: role == Role::Node,
    })
}

/// Whether a registered role runs with the PATH written into its service (Linux and macOS; a Windows logon task runs with the user's
/// login environment).
fn service_takes_path() -> bool {
    !cfg!(windows)
}

/// The command line a person would type for `spec`, for the message before registering.
fn shown(spec: &ServiceSpec) -> String {
    std::iter::once(spec.program.as_os_str())
        .chain(spec.args.iter().map(OsString::as_os_str))
        .map(|a| {
            let a = a.to_string_lossy();
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.into_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Says why a `service_*` call failed: in the user's words when the platform named the problem (no user service manager in this
/// session, something in the way of the service file), otherwise with `key` and the system's own reason.
fn failed(say: &Say, key: &'static str, name: &str, e: &std::io::Error) {
    match agora_platform::service_problem(e) {
        Some(ServiceProblem::NoUserManager) => {
            say.err(key!("service-no-user-manager"), &[("name", name.into())])
        }
        Some(ServiceProblem::InTheWay(p)) => say.err(
            key!("service-in-the-way"),
            &[("path", p.display().to_string().into())],
        ),
        Some(ServiceProblem::NotOurs(p)) => say.err(
            key!("service-not-ours"),
            &[
                ("name", name.into()),
                ("path", p.display().to_string().into()),
            ],
        ),
        Some(ServiceProblem::Root) => say.err(key!("service-root"), &[]),
        Some(ServiceProblem::NoConfigFolder) => say.err(key!("service-no-config-folder"), &[]),
        Some(ServiceProblem::NotLoaded(p)) => say.err(
            key!("service-not-loaded"),
            &[
                ("name", name.into()),
                ("path", p.display().to_string().into()),
            ],
        ),
        Some(ServiceProblem::TurnedOffInSettings) => say.err(
            key!("service-turned-off-in-settings"),
            &[("name", name.into())],
        ),
        Some(ServiceProblem::Overridden(ps)) => say.err(
            key!("service-overridden"),
            &[("name", name.into()), ("paths", paths(ps).into())],
        ),
        None => say.err(
            key,
            &[("name", name.into()), ("reason", e.to_string().into())],
        ),
    }
}

/// Paths for a message, each in quotes (a path may hold a space or a comma).
fn paths(ps: &[std::path::PathBuf]) -> String {
    ps.iter()
        .map(|p| format!("\"{}\"", p.display()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether `agora service` may act in this process (Linux: not as root, and with a folder for the user's units); says why not.
fn may_act(say: &Say) -> bool {
    match agora_platform::service_precheck() {
        Ok(()) => true,
        Err(e) => {
            failed(say, key!("frontdoor-failed"), "", &e);
            false
        }
    }
}

/// Whether the registered service `name` is Agora's own. When it is not (a systemd unit of the same name written by hand), or that
/// cannot be told, it says so and the caller leaves it alone.
fn mine(say: &Say, name: &str) -> bool {
    match agora_platform::service_foreign(name) {
        Ok(None) => true,
        Ok(Some(theirs)) => {
            say.err(
                key!("service-not-ours"),
                &[
                    ("name", name.into()),
                    ("path", theirs.display().to_string().into()),
                ],
            );
            false
        }
        Err(e) => {
            failed(say, key!("service-status-failed"), name, &e);
            false
        }
    }
}

/// t-13285: the Agora folder the registered login service `name` starts, when that is not `h`. `None` when it is `h`, or when this
/// system does not say.
fn other_folder(h: &Path, name: &str) -> Option<std::path::PathBuf> {
    match crate::update::service_folder(&[name.to_string()], h, agora_platform::service_home) {
        crate::update::ServiceFolder::Other(folder) => Some(folder),
        crate::update::ServiceFolder::This | crate::update::ServiceFolder::Unknown => None,
    }
}

/// What a message about such a service names: the role, the service, the `folder` it starts and this command's own.
fn folders(label: Arg, name: &str, folder: &Path, h: &Path) -> [(&'static str, Arg); 4] {
    [
        ("role", label),
        ("name", name.to_string().into()),
        ("folder", folder.display().to_string().into()),
        ("home", h.display().to_string().into()),
    ]
}

/// `agora service install|remove|status`.
pub fn service(say: &Say, op: &str) -> ExitCode {
    if !agora_platform::SERVICES_SUPPORTED {
        say.err(key!("service-unsupported"), &[]);
        return ExitCode::from(1);
    }
    // Built in, but this machine has no way to use it (Linux without systemd's `systemctl`).
    if !agora_platform::services_available() {
        say.err(key!("service-unavailable"), &[]);
        return ExitCode::from(1);
    }
    if !may_act(say) {
        return ExitCode::from(1);
    }
    let h = home();
    let Some(m) = frontdoor::load(&h) else {
        frontdoor::settings_error(say, &h);
        return ExitCode::from(1);
    };
    match op {
        "install" => install_roles(say, &h, &roles(&m), false),
        "remove" => remove(say, &h, &m),
        _ => status(say, &h, &m),
    }
}

pub(crate) fn install_at_setup(say: &Say, h: &Path, m: &Machine) -> ExitCode {
    install_roles(say, h, &roles(m), true)
}

/// Registers `role`'s login service alone (`agora hub standby enable`: the other roles' services stay exactly as they are, a unit
/// turned off by hand included).
pub(crate) fn install_role(say: &Say, h: &Path, role: Role) -> ExitCode {
    install_roles(say, h, &[role], false)
}

fn install_roles(say: &Say, h: &Path, roles: &[Role], setup: bool) -> ExitCode {
    // Before anything is written (`sudo` would leave root's folders in the user's Agora folder).
    if !may_act(say) {
        return ExitCode::from(1);
    }
    // t-5219 F2560: Agora's folder is made (or closed) as the person's only before anything is put in it.
    crate::private_home(h);
    for d in ["run", "logs"] {
        if let Err(e) = std::fs::create_dir_all(h.join(d)) {
            if crate::storagecheck::say_denied(say, &h.join(d), &e) {
                return ExitCode::from(1);
            }
            say.err(
                key!("frontdoor-failed"),
                &[("reason", e.to_string().into())],
            );
            return ExitCode::from(1);
        }
    }
    let mut code = ExitCode::SUCCESS;
    let mut registered = false;
    for &role in roles {
        let label: Arg = role.label(say).into();
        let spec = match spec(say, h, role) {
            Ok(s) => s,
            Err(e) => {
                say.err(
                    key!("frontdoor-failed"),
                    &[("reason", e.to_string().into())],
                );
                return ExitCode::from(1);
            }
        };
        let mut was_off = false;
        // A second `install` changes nothing and says so (to register it anew, `remove` first).
        match agora_platform::service_status(&spec.name) {
            // A unit of the same name made by hand: left as it is, and this install did not do what was asked.
            Ok(ServiceState::Installed { .. }) if !mine(say, &spec.name) => {
                code = ExitCode::from(1);
                continue;
            }
            // Agora's own, for another Agora folder: which of the two starts at login is the person's choice, never changed here.
            Ok(ServiceState::Installed { .. }) if other_folder(h, &spec.name).is_some() => {
                if let Some(folder) = other_folder(h, &spec.name) {
                    say.err(
                        key!("service-already-other-folder"),
                        &folders(label, &spec.name, &folder, h),
                    );
                }
                code = ExitCode::from(1);
                continue;
            }
            // Agora's own and enabled: nothing changes, unless systemd also reads other files for it (a drop-in added since).
            Ok(ServiceState::Installed { enabled: true }) => {
                match agora_platform::service_drop_ins(&spec.name) {
                    Ok(others) if others.is_empty() => {
                        // A unit Agora wrote earlier that a newer Agora would write differently is rewritten (and reloaded); the
                        // running service is never restarted from here.
                        match agora_platform::service_unit_differs(&spec) {
                            Ok(true) => match agora_platform::service_install(&spec) {
                                Ok(()) => {
                                    say.out(
                                        key!("service-updated"),
                                        &[("role", label), ("name", spec.name.clone().into())],
                                    );
                                    registered = true;
                                }
                                Err(e) => {
                                    failed(say, key!("service-install-failed"), &spec.name, &e);
                                    code = ExitCode::from(1);
                                }
                            },
                            Ok(false) => {
                                say.out(
                                    key!("service-already"),
                                    &[("role", label), ("name", spec.name.clone().into())],
                                );
                                registered = true;
                            }
                            Err(e) => {
                                failed(say, key!("service-status-failed"), &spec.name, &e);
                                code = ExitCode::from(1);
                            }
                        }
                    }
                    Ok(others) => {
                        say.err(
                            key!("service-already-overridden"),
                            &[
                                ("role", label),
                                ("name", spec.name.clone().into()),
                                ("paths", paths(&others).into()),
                            ],
                        );
                        code = ExitCode::from(1);
                    }
                    Err(e) => {
                        failed(say, key!("service-status-failed"), &spec.name, &e);
                        code = ExitCode::from(1);
                    }
                }
                continue;
            }
            // Agora's own but turned off: registered again below, which turns it on (and says so once it did), never "already
            // starts". One the system refuses to turn on (switched off in macOS's Login Items) gets only that error.
            Ok(ServiceState::Installed { enabled: false }) => was_off = true,
            Ok(ServiceState::NotInstalled) => {}
            Err(e) => {
                failed(say, key!("service-status-failed"), &spec.name, &e);
                code = ExitCode::from(1);
                continue;
            }
        }
        // What the system would change on the way (`%` expands in a Windows task) or cannot carry (a line break in a systemd unit, a
        // relative path): refused with the path named.
        if let Some((bad, why)) = agora_platform::service_refusal(&spec) {
            let path: Arg = bad.to_string_lossy().into_owned().into();
            let key = match why {
                ServiceRefusal::Expands | ServiceRefusal::CannotCarry => key!("service-bad-path"),
                ServiceRefusal::ControlCharacter => key!("service-bad-path-control"),
                ServiceRefusal::NotAbsolute => key!("service-bad-path-relative"),
                ServiceRefusal::Backslash => key!("service-bad-path-backslash"),
                ServiceRefusal::ProgramCharacter => key!("service-bad-program"),
            };
            say.err(key, &[("path", path)]);
            code = ExitCode::from(1);
            continue;
        }
        say.out(
            key!("service-registering"),
            &[
                ("role", label.clone()),
                ("name", spec.name.clone().into()),
                ("command", shown(&spec).into()),
            ],
        );
        if let Err(e) = agora_platform::service_install(&spec) {
            // The first run already brought up the roles. They share the same login session.
            if setup
                && !registered
                && matches!(
                    agora_platform::service_problem(&e),
                    Some(ServiceProblem::NoUserManager)
                )
            {
                say.err(key!("service-setup-no-manager"), &[]);
                return ExitCode::from(1);
            }
            failed(say, key!("service-install-failed"), &spec.name, &e);
            code = ExitCode::from(1);
            continue;
        }
        if was_off {
            say.out(
                key!("service-was-off"),
                &[("role", label.clone()), ("name", spec.name.clone().into())],
            );
        }
        registered = true;
        // Registered. Started now only when nothing holds the role already (a supervisor started now would only refuse the lock).
        if let Some(l) = frontdoor::holder(h, role) {
            say.out(
                key!("service-installed-running"),
                &[
                    ("role", label),
                    ("name", spec.name.clone().into()),
                    ("pid", i64::from(l.pid).into()),
                ],
            );
            continue;
        }
        match agora_platform::service_start(&spec.name) {
            Ok(()) => say.out(
                key!("service-installed"),
                &[("role", label), ("name", spec.name.clone().into())],
            ),
            Err(e) => {
                say.err(
                    key!("service-installed-not-started"),
                    &[
                        ("role", label),
                        ("name", spec.name.clone().into()),
                        ("reason", e.to_string().into()),
                    ],
                );
                code = ExitCode::from(1);
            }
        }
    }
    // #1262: the unit gets this shell's PATH (`spec`). A shell with no terminal at all (an `ssh host agora service install`) skipped
    // its start file, so a folder only that file adds (`~/.bashrc`) is missing there, and a tool found only through it looks not
    // installed to the node. Said once, where the PATH is written at all. Neither input nor output a terminal: `curl … | sh` (the
    // installer's `--service`) reads a pipe but writes to the person's terminal, whose shell read its start file. A heuristic: an
    // `ssh -t` has a terminal and no start file, and is not caught.
    if registered
        && service_takes_path()
        && !std::io::stdin().is_terminal()
        && !std::io::stdout().is_terminal()
    {
        say.err(key!("service-path-not-interactive"), &[]);
    }
    // A systemd user manager runs only while the user is logged in, unless lingering is turned on: Agora says so and never does it.
    if registered && agora_platform::SERVICES_NEED_LINGER_FOR_BOOT {
        say.out(key!("service-linger-hint"), &[]);
    }
    code
}

fn remove(say: &Say, h: &Path, m: &Machine) -> ExitCode {
    let mut code = ExitCode::SUCCESS;
    // The standby first, then the node, then the hub, as `agora down`. Ending a Windows task ends only its window host, so each role
    // is stopped through its lock before its service is removed.
    for role in roles(m).into_iter().rev() {
        let _ = remove_role(say, h, m, role, &mut code);
    }
    code
}

/// What [`remove_role`] did with a role's login service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Removed {
    /// None was registered (nothing to do), or Agora's was removed.
    Gone,
    /// One of that name that Agora did not write, or ([`remove_own_role`]) that starts another Agora folder: left as it is.
    NotMine,
    /// It could not be asked about or removed: it may still be registered.
    Failed,
}

/// [`remove_role`] for a command that is not the person's own `agora service remove` (`agora hub standby disable`, the end of a
/// takeover): an entry that starts another Agora folder is left exactly as it is, without a word.
pub(crate) fn remove_own_role(
    say: &Say,
    h: &Path,
    m: &Machine,
    role: Role,
    code: &mut ExitCode,
) -> Removed {
    if other_folder(h, &service_name(role)).is_some() {
        return Removed::NotMine;
    }
    remove_role(say, h, m, role, code)
}

/// Removes `role`'s login service, stopping the role first, when it is registered and Agora's; one that starts another Agora folder is
/// named and removed too, and this folder's role goes on.
fn remove_role(say: &Say, h: &Path, m: &Machine, role: Role, code: &mut ExitCode) -> Removed {
    let name = service_name(role);
    let label: Arg = role.label(say).into();
    // Only a registered service is removed, and only then is its role stopped: `remove` on a machine without one leaves a role
    // started by hand alone (`agora down` stops that).
    match agora_platform::service_status(&name) {
        Ok(ServiceState::NotInstalled) => {
            say.out(key!("service-none"), &[("role", label)]);
            return Removed::Gone;
        }
        // A unit of the same name made by hand is not Agora's to stop or remove.
        Ok(ServiceState::Installed { .. }) if !mine(say, &name) => {
            *code = ExitCode::from(1);
            return Removed::NotMine;
        }
        Ok(ServiceState::Installed { .. }) => {}
        Err(e) => {
            failed(say, key!("service-status-failed"), &name, &e);
            *code = ExitCode::from(1);
            return Removed::Failed;
        }
    }
    // Drop-ins Agora did not write stay; they are named after the removal.
    let drop_ins = agora_platform::service_drop_ins(&name).unwrap_or_default();
    match other_folder(h, &name) {
        // It starts another folder's Agora: named before it goes, and the role that runs in this folder is not its to stop.
        Some(folder) => {
            say.out(
                key!("service-removing-other-folder"),
                &folders(label.clone(), &name, &folder, h),
            );
        }
        None => {
            frontdoor::stop_role(say, h, Some(m), role, code);
        }
    }
    match agora_platform::service_remove(&name) {
        Ok(true) => {
            say.out(
                key!("service-removed"),
                &[("role", label), ("name", name.clone().into())],
            );
            let left: Vec<_> = drop_ins
                .into_iter()
                .filter(|p| std::fs::symlink_metadata(p).is_ok())
                .collect();
            if !left.is_empty() {
                say.out(
                    key!("service-drop-ins-left"),
                    &[("name", name.into()), ("paths", paths(&left).into())],
                );
            }
            Removed::Gone
        }
        Ok(false) => {
            say.out(key!("service-none"), &[("role", label)]);
            Removed::Gone
        }
        Err(e) => {
            failed(say, key!("service-remove-failed"), &name, &e);
            *code = ExitCode::from(1);
            Removed::Failed
        }
    }
}

fn status(say: &Say, h: &Path, m: &Machine) -> ExitCode {
    let mut code = ExitCode::SUCCESS;
    for role in roles(m) {
        let name = service_name(role);
        let label: Arg = role.label(say).into();
        match agora_platform::service_status(&name) {
            // One of the same name that Agora did not write (a LaunchAgent or a unit made by hand): named as not Agora's, never as
            // Agora's login service.
            Ok(ServiceState::Installed { .. }) if !mine(say, &name) => {}
            Ok(ServiceState::Installed { enabled }) => {
                say.out(
                    if enabled {
                        key!("service-status-installed")
                    } else {
                        key!("service-status-disabled")
                    },
                    &[("role", label.clone()), ("name", name.clone().into())],
                );
                if let Some(folder) = other_folder(h, &name) {
                    let text = say.text(
                        key!("service-status-other-folder"),
                        &folders(label, &name, &folder, h),
                    );
                    let _ = std::io::Write::write_fmt(
                        &mut std::io::stdout(),
                        format_args!("  {text}\n"),
                    );
                }
                // What else systemd reads for it (a drop-in, a unit file not written by Agora) can change what it runs.
                match agora_platform::service_drop_ins(&name) {
                    Ok(others) if others.is_empty() => {}
                    Ok(others) => {
                        let _ = std::io::Write::write_fmt(
                            &mut std::io::stdout(),
                            format_args!(
                                "  {}\n",
                                say.text(
                                    key!("service-status-overridden"),
                                    &[("paths", paths(&others).into())]
                                )
                            ),
                        );
                    }
                    Err(e) => {
                        failed(say, key!("service-status-failed"), &name, &e);
                        code = ExitCode::from(1);
                    }
                }
            }
            Ok(ServiceState::NotInstalled) => {
                say.out(key!("service-status-not-installed"), &[("role", label)])
            }
            Err(e) => {
                failed(say, key!("service-status-failed"), &name, &e);
                code = ExitCode::from(1);
            }
        }
        // "Is it running?" is the lock's answer, whoever started it (the service, `agora`, a person).
        match frontdoor::holder(h, role) {
            Some(l) => {
                let _ = std::io::Write::write_fmt(
                    &mut std::io::stdout(),
                    format_args!(
                        "  {}\n",
                        say.text(
                            key!("service-status-running"),
                            &[("pid", i64::from(l.pid).into())]
                        )
                    ),
                );
            }
            None => {
                let _ = std::io::Write::write_fmt(
                    &mut std::io::stdout(),
                    format_args!("  {}\n", say.text(key!("service-status-stopped"), &[])),
                );
            }
        }
    }
    code
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn each_role_has_its_own_service_named_from_the_binary() {
        assert_eq!(service_name(Role::Node), format!("{NAME_PREFIX}-node"));
        assert_eq!(service_name(Role::Hub), format!("{NAME_PREFIX}-hub"));
        assert_eq!(
            service_name(Role::Standby),
            format!("{NAME_PREFIX}-standby")
        );
        assert_eq!(NAME_PREFIX, "agora");
    }

    /// ADR-0086 step 4: a machine that keeps a standby copy gets its own service, the standby's supervisor in the foreground, listed
    /// last (so `remove` stops it first); one that does not, none.
    #[test]
    fn the_standby_gets_a_service_only_where_the_machine_lists_it() {
        let say = Say(agora_i18n::Catalog::for_locale("en"));
        let h = std::env::temp_dir().join("agora home");
        let mut m = frontdoor::Machine::joined(&h);
        assert_eq!(roles(&m), vec![Role::Node]);
        m.roles.push("standby".into());
        assert_eq!(roles(&m), vec![Role::Node, Role::Standby]);
        let s = spec(&say, &h, Role::Standby).unwrap();
        let args: Vec<String> = s
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args[..2], ["supervise".to_string(), "standby".to_string()]);
        assert_eq!(args.last().map(String::as_str), Some("--log"));
        assert!(
            !s.keep_children_on_stop,
            "the standby has no children to outlive it"
        );
    }

    /// F519301: one entry for any role is the person's own arrangement, and what the system could not say is never "nothing there".
    #[test]
    fn a_machine_starts_at_login_only_when_each_of_its_roles_does() {
        let (on, off, none) = (
            || Ok(ServiceState::Installed { enabled: true }),
            || Ok(ServiceState::Installed { enabled: false }),
            || Ok(ServiceState::NotInstalled),
        );
        let err = || Err(std::io::Error::other("no answer"));
        assert_eq!(at_login_of([none()]), AtLogin::Unset);
        assert_eq!(at_login_of([none(), none()]), AtLogin::Unset);
        assert_eq!(at_login_of([on(), on()]), AtLogin::Set);
        assert_eq!(at_login_of([on(), none()]), AtLogin::Partly);
        assert_eq!(at_login_of([off()]), AtLogin::Partly);
        assert_eq!(at_login_of([none(), err()]), AtLogin::Unknown);
        assert_eq!(at_login_of([]), AtLogin::Unknown);
    }

    #[test]
    fn status_and_doctor_say_when_agora_does_not_start_at_login() {
        let say = Say(agora_i18n::Catalog::for_locale("en"));
        let line = |s| not_at_login_text(&say, Role::Node, "agora-node", s);
        assert_eq!(line(ServiceState::Installed { enabled: true }), None);
        let none = line(ServiceState::NotInstalled).unwrap();
        assert!(none.contains("agora service install"), "{none}");
        let off = line(ServiceState::Installed { enabled: false }).unwrap();
        assert!(
            off.contains("agora-node") && off.contains("turned off"),
            "{off}"
        );

        assert!(doctor_checks(AtLogin::Unknown).is_empty());
        for at in [AtLogin::Set, AtLogin::Unset, AtLogin::Partly] {
            let checks = doctor_checks(at);
            assert_eq!(checks.len(), 1);
            assert!(crate::doctor_sentence(&checks[0]).is_some(), "{at:?}");
            assert!(agora_node::doctor::healthy(&checks), "{at:?}");
        }
    }

    #[test]
    fn doctor_names_a_login_service_that_runs_another_program() {
        let base = std::env::temp_dir().join("agora-login-program");
        let (own, other) = (base.join("agora"), base.join("old").join("agora"));
        let checks = other_program_checks(
            &[
                ("agora-hub".into(), Some(own.clone())),
                ("agora-node".into(), Some(other.clone())),
                ("agora-standby".into(), None),
            ],
            &own,
        );
        assert_eq!(checks.len(), 1, "{checks:?}");
        assert_eq!(checks[0].detail, "agora-node");
        assert_eq!(checks[0].args, [("program", other.display().to_string())]);
        assert!(crate::doctor_sentence(&checks[0]).is_some());
    }

    #[test]
    fn the_service_runs_the_supervisor_in_the_foreground_with_its_folder_and_log() {
        let say = Say(agora_i18n::Catalog::for_locale("en"));
        let h = std::env::temp_dir().join("agora home");
        let s = spec(&say, &h, Role::Node).unwrap();
        assert!(s.work_dir.is_absolute());
        // A relative Agora folder is made absolute: the service runs from no particular folder.
        let rel = spec(&say, Path::new("rel-home"), Role::Node).unwrap();
        assert!(rel.work_dir.is_absolute() && rel.work_dir.ends_with("rel-home"));
        assert!(Path::new(&rel.args[3]).is_absolute());
        let args: Vec<String> = s
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            ["supervise", "node", "--home", &h.to_string_lossy(), "--log"]
        );
        assert_eq!(s.work_dir, h);
        assert!(s.restart_supervisor_on_failure);
        assert!(shown(&s).contains(&format!("\"{}\"", h.display())));
    }
}
