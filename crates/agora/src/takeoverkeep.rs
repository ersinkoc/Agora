//! ADR-0086 Amendment F: a takeover made by hand asks once, after its record is signed and kept, whether this machine runs the hub from
//! now on. Asked at a terminal only, and no is the default: then nothing changes and the person starts the hub as before. On yes the hub
//! role, its folder, address and names are saved, the hub starts as this machine's other roles do, and this machine's node follows the
//! record. Every step works on the record already signed; none signs another.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_i18n::key;

use crate::frontdoor::{Machine, Role};
use crate::servicecmd::AtLogin;
use crate::{Opts, Say};

/// How long a login service has to start its hub before the hub is started under Agora's own supervisor.
const SERVICE_START: Duration = Duration::from_secs(10);
/// How long the started hub has to answer with the takeover's certificate.
const ANSWERS: Duration = Duration::from_secs(20);

/// A takeover that is done: the record of `epoch` is in force in `dir`, and `file` holds it for `agora node follow`.
pub(crate) struct Taken {
    pub epoch: u64,
    pub file: PathBuf,
    pub dir: PathBuf,
    pub listen: String,
    pub names: Vec<String>,
    /// Whether to ask: at a terminal, and nothing in the way ([`plan`]).
    pub ask: bool,
}

/// What this machine's settings say about running the hub from `dir` on `listen`.
#[derive(Debug, PartialEq, Eq)]
enum Keep {
    /// Nothing is in the way: the question comes after the takeover.
    Ask,
    /// It is set up to run exactly this hub already.
    Already,
    /// It runs the hub of another folder.
    OtherHub(PathBuf),
    /// The hub's login service starts another Agora folder.
    OtherService(PathBuf),
    /// The hub's login service was not written by Agora.
    ForeignService(PathBuf),
    /// `machine.toml` is there but cannot be read.
    Unreadable,
}

fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// `m`: `None` when there is no `machine.toml`; `Some(None)` when it cannot be read.
fn settings_say(m: Option<Option<&Machine>>, dir: &Path, listen: &str) -> Keep {
    match m {
        None => Keep::Ask,
        Some(None) => Keep::Unreadable,
        Some(Some(m)) if !m.has("hub") => Keep::Ask,
        Some(Some(m)) if absolute(&m.hub_dir) != absolute(dir) => Keep::OtherHub(m.hub_dir.clone()),
        Some(Some(m)) if m.hub_listen == listen => Keep::Already,
        Some(Some(_)) => Keep::Ask,
    }
}

/// Shown before the person types the old hub's name: what this machine is set up to run, and what running the hub here from now on would
/// save. Something in the way is named here, and then the question does not come. Reads only.
pub(crate) fn plan(say: &Say, home: &Path, dir: &Path, listen: &str, names: &[String]) -> bool {
    let m = crate::frontdoor::settings(home);
    let keep = match settings_say(m.as_ref().map(Option::as_ref), dir, listen) {
        Keep::Ask => match crate::servicecmd::hub_service(home) {
            crate::servicecmd::HubService::Free => Keep::Ask,
            crate::servicecmd::HubService::OtherFolder(folder) => Keep::OtherService(folder),
            crate::servicecmd::HubService::Foreign(path) => Keep::ForeignService(path),
        },
        other => other,
    };
    let path = |p: &Path| p.display().to_string();
    let runs = |m: &Machine| {
        m.roles
            .iter()
            .filter_map(|r| {
                [Role::Hub, Role::Node, Role::Standby]
                    .into_iter()
                    .find(|x| x.name() == r)
                    .map(|x| x.label(say))
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    match &keep {
        Keep::Ask => {
            let now = match m.flatten() {
                None => say.text(key!("cli-takeover-keep-none"), &[]),
                Some(m) if crate::servicecmd::at_login(home, &m) == AtLogin::Set => say.text(
                    key!("cli-takeover-keep-at-login"),
                    &[("runs", runs(&m).into())],
                ),
                Some(m) => runs(&m),
            };
            say.out(
                key!("cli-takeover-keep-plan"),
                &[
                    (
                        "machine",
                        agora_platform::hostname()
                            .map(|n| agora_node::device_trust::shown(&n, 64))
                            .unwrap_or_default()
                            .into(),
                    ),
                    ("runs", now.into()),
                    ("dir", path(&absolute(dir)).into()),
                    ("listen", listen.to_string().into()),
                ],
            );
            if !names.is_empty() {
                let names = agora_node::device_trust::shown(&names.join(", "), 256);
                say.out(key!("cli-takeover-keep-names"), &[("names", names.into())]);
            }
        }
        Keep::Already => {}
        Keep::OtherHub(folder) => say.out(
            key!("cli-takeover-keep-other-hub"),
            &[("folder", path(folder).into())],
        ),
        Keep::OtherService(folder) => say.out(
            key!("cli-takeover-keep-other-service"),
            &[("folder", path(folder).into())],
        ),
        Keep::ForeignService(file) => say.out(
            key!("cli-takeover-keep-foreign-service"),
            &[("path", path(file).into())],
        ),
        Keep::Unreadable => say.out(key!("cli-takeover-keep-unreadable"), &[]),
    }
    keep == Keep::Ask
}

/// The question, once the record is kept. Only a typed yes is a yes: Enter, another word, an answer that came too fast three times or a
/// terminal that went away is a no.
pub(crate) fn asked(say: &Say, taken: &Taken) -> bool {
    taken.ask
        && matches!(
            crate::paircmd::ask(say, &say.text(key!("cli-takeover-keep-question"), &[])),
            crate::paircmd::Answer::Yes
        )
}

/// How the hub is started by hand, and the record for the other machines: what a takeover ends with unless the hub was set up to run here.
pub(crate) fn say_done(say: &Say, taken: &Taken) {
    let h = crate::home();
    // Compare paths as written. An alias can safely fall back to the explicit command.
    let start = if crate::frontdoor::load(&h)
        .is_some_and(|m| m.has("hub") && m.hub_dir == taken.dir && m.hub_listen == taken.listen)
    {
        key!("cli-takeover-start-configured")
    } else if taken.dir == h.join("hub") {
        key!("cli-takeover-start-here")
    } else {
        key!("cli-takeover-start-folder")
    };
    let startup = say.text(
        start,
        &[
            ("listen", taken.listen.clone().into()),
            ("dir", taken.dir.display().to_string().into()),
        ],
    );
    say.out(
        key!("cli-takeover-done"),
        &[
            ("epoch", (taken.epoch as i64).into()),
            ("file", taken.file.display().to_string().into()),
            ("startup", startup.into()),
        ],
    );
}

/// `m` with the hub role on the takeover's folder, address and names; everything else stays.
fn with_hub(mut m: Machine, taken: &Taken) -> Machine {
    if !m.has("hub") {
        m.roles.push("hub".into());
    }
    m.hub_listen = taken.listen.clone();
    m.hub_dir = absolute(&taken.dir);
    let mut names: Vec<String> = Vec::new();
    for n in &taken.names {
        if !names.contains(n) {
            names.push(n.clone());
        }
    }
    m.hub_names = names;
    m
}

/// Where a hub that was just given to this machine starts from, and what follows it.
pub(crate) struct Serve<'a> {
    pub home: &'a Path,
    /// The settings to save, the hub role in them.
    pub machine: &'a Machine,
    pub record: &'a Path,
    pub data: Option<PathBuf>,
    /// Through the hub's login service.
    pub service: bool,
}

/// After a takeover, by hand or automatic: the settings are saved once, the hub starts, this machine's node follows the record. The
/// steps that failed; the record stays, since nothing can undo it.
pub(crate) fn serve(say: &Say, s: &Serve<'_>) -> Vec<&'static str> {
    let mut failed: Vec<&'static str> = Vec::new();
    // Where a role's lock and log go: a machine whose node was only ever run by hand has neither folder.
    crate::private_home(s.home);
    let folders = ["run", "logs"]
        .iter()
        .try_for_each(|d| std::fs::create_dir_all(s.home.join(d)));
    if folders.is_err() || crate::frontdoor::save(s.home, s.machine).is_err() {
        failed.push("roles");
    } else {
        // A login service that cannot be set up (one that starts another folder's hub, t-13285) must not leave the network without a
        // hub: it starts under its own supervisor then. So it does when the service was registered already, which starts nothing by
        // itself, or does not bring the hub up in time.
        if s.service && crate::servicecmd::install_role(say, s.home, Role::Hub) == ExitCode::SUCCESS
        {
            let end = Instant::now() + SERVICE_START;
            while crate::frontdoor::holder(s.home, Role::Hub).is_none() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        if crate::frontdoor::ensure(say, s.home, s.machine, Role::Hub, None).is_err() {
            failed.push("hub_start");
        }
    }
    let followed = agora_node::hub_record::read_file(s.record).is_some_and(|r| {
        let follow = Opts {
            positional: vec![s.record.display().to_string()],
            yes: true,
            fingerprints: vec![r.ca_fingerprint],
            data: s.data.clone(),
            ..Opts::default()
        };
        crate::followcmd::node_follow(say, &follow) == ExitCode::SUCCESS
    });
    if !followed {
        failed.push("node_follow");
    }
    failed
}

/// The hub of `m` answers at its address with this folder's certificate, and the record in force there is the takeover's.
fn serves(m: &Machine, epoch: u64) -> bool {
    let end = Instant::now() + ANSWERS;
    while !crate::frontdoor::own_hub_answers(m) {
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    agora_hub::store::SqliteStore::open(&m.hub_dir.join("hub.db"))
        .and_then(|store| agora_hub::projection::View::rebuild(&store))
        .is_ok_and(|(view, _)| view.hub_record.is_some_and(|r| r.epoch == epoch))
}

/// The person said yes. `machine`: this machine's settings as they are to stay (a standby role that ended is out of them already).
pub(crate) fn keep(say: &Say, o: &Opts, machine: Option<Machine>, taken: &Taken) -> ExitCode {
    let h = crate::home();
    let m = with_hub(machine.unwrap_or_else(|| Machine::joined(&h)), taken);
    let mut failed = serve(
        say,
        &Serve {
            home: &h,
            machine: &m,
            record: &taken.file,
            data: o.data.clone(),
            service: crate::servicecmd::registered_here(&h),
        },
    );
    let started = !failed.iter().any(|f| matches!(*f, "roles" | "hub_start"));
    if started && !serves(&m, taken.epoch) {
        failed.push("hub_start");
    }
    let epoch = ("epoch", (taken.epoch as i64).into());
    let file = ("file", taken.file.display().to_string().into());
    if !failed.is_empty() {
        for step in &failed {
            say.err(
                match *step {
                    "roles" => key!("cli-takeover-keep-not-saved"),
                    "hub_start" => key!("cli-takeover-keep-not-started"),
                    _ => key!("cli-takeover-keep-not-followed"),
                },
                std::slice::from_ref(&file),
            );
        }
        // The record is signed already: starting this folder's hub is all that is left, by hand where the settings do not hold it.
        if failed.iter().any(|s| *s != "node_follow") {
            say.err(
                key!("cli-takeover-keep-by-hand"),
                &[
                    epoch,
                    (
                        "command",
                        by_hand(&m.hub_listen, &m.hub_names, &m.hub_dir).into(),
                    ),
                ],
            );
        }
        return ExitCode::from(1);
    }
    say.out(
        key!("cli-takeover-kept"),
        &[epoch, file, ("listen", m.hub_listen.clone().into())],
    );
    crate::frontdoor::ask_login_after_takeover(say, &h, &m);
    ExitCode::SUCCESS
}

/// Beside the database of a hub that stepped down: the epoch of the record the person was asked about and said no to.
const KEPT_ROLE_FILE: &str = "hub-role-kept";

/// The record this machine's hub stepped down for, when its node follows that record or a newer one of the same Agora. Reads only.
fn moved_away(home: &Path, m: &Machine) -> Option<agora_protocol::v1::HubRecord> {
    if !m.has("hub") || !m.has("node") {
        return None;
    }
    let down = agora_hub::hub_record::stepped_down_for(&m.hub_dir)?;
    let follows = agora_node::hub_record::read(&home.join("data"))?;
    // Its own CA pinned still: the node would go on dialling this hub.
    let pinned = std::fs::read_to_string(crate::hubcli::link_dir().join("ca.pem")).ok()?;
    (follows.group_id == down.group_id
        && follows.epoch >= down.epoch
        && pinned.trim() == follows.ca_cert_pem.trim())
    .then_some(down)
}

/// `agora` at a terminal on the machine whose hub was taken over: once per takeover, whether to stop starting that hub here. It serves
/// nothing any more. No is the default. Yes stops it and takes its login service and its role away; its data, this machine's node and
/// every other setting stay.
pub(crate) fn offer_retire(say: &Say, home: &Path, m: &mut Machine) {
    let Some(down) = moved_away(home, m) else {
        return;
    };
    let asked = m.hub_dir.join(KEPT_ROLE_FILE);
    let epoch = down.epoch.to_string();
    if std::fs::read_to_string(&asked).is_ok_and(|e| e.trim() == epoch) {
        return;
    }
    let dir = m.hub_dir.display().to_string();
    say.out(
        key!("cli-takeover-retire-offer"),
        &[
            (
                "name",
                agora_node::device_trust::shown(&down.hub_name, 64).into(),
            ),
            ("dir", dir.clone().into()),
        ],
    );
    match crate::paircmd::ask(say, &say.text(key!("cli-takeover-retire-question"), &[])) {
        crate::paircmd::Answer::Yes => {}
        crate::paircmd::Answer::No => {
            // Asked once: one that cannot be written is only asked again.
            let _ = agora_platform::write_private(&asked, epoch.as_bytes());
            return;
        }
        crate::paircmd::Answer::Gone => return,
    }
    let failed = || say.err(key!("cli-takeover-retire-failed"), &[]);
    let mut code = ExitCode::SUCCESS;
    // Its service first: one left registered would start it again. Then the hub, wherever it was started from.
    if crate::servicecmd::remove_own_role(say, home, m, Role::Hub, &mut code)
        == crate::servicecmd::Removed::Failed
    {
        return failed();
    }
    crate::frontdoor::stop_role(say, home, Some(m), Role::Hub, &mut code);
    if crate::frontdoor::holder(home, Role::Hub).is_some() {
        return failed();
    }
    let mut without = m.clone();
    without.roles.retain(|r| r != "hub");
    if crate::frontdoor::save(home, &without).is_err() {
        return failed();
    }
    *m = without;
    say.out(key!("cli-takeover-retired"), &[("dir", dir.into())]);
}

/// The command that runs this hub in the foreground, as a person types it.
fn by_hand(listen: &str, names: &[String], dir: &Path) -> String {
    let mut c = format!("agora hub run --listen {listen}");
    for n in names {
        c.push_str(&format!(" --name {n}"));
    }
    c.push_str(&format!(" --hub-dir \"{}\"", dir.display()));
    c
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn machine(roles: &[&str], dir: &str, listen: &str) -> Machine {
        let mut m = Machine::joined(Path::new("/h"));
        m.roles = roles.iter().map(|r| r.to_string()).collect();
        m.hub_dir = dir.into();
        m.hub_listen = listen.into();
        m
    }

    #[test]
    fn only_another_hub_or_settings_nobody_can_read_are_in_the_way() {
        let base = std::env::temp_dir();
        let (hub, other) = (base.join("hub"), base.join("other"));
        let l = "0.0.0.0:7443";
        let at = |roles: &[&str], dir: &Path, listen: &str| {
            let m = machine(roles, dir.to_str().unwrap(), listen);
            settings_say(Some(Some(&m)), &hub, l)
        };
        assert_eq!(settings_say(None, &hub, l), Keep::Ask);
        assert_eq!(settings_say(Some(None), &hub, l), Keep::Unreadable);
        // A machine that only joined: its hub folder is no hub's.
        assert_eq!(at(&["node"], &other, ""), Keep::Ask);
        assert_eq!(
            at(&["hub", "node"], &other, l),
            Keep::OtherHub(other.clone())
        );
        assert_eq!(at(&["hub", "node"], &hub, l), Keep::Already);
        // Its own hub on another address: the takeover's address is the one asked about.
        assert_eq!(at(&["hub", "node"], &hub, "127.0.0.1:7443"), Keep::Ask);
    }

    #[test]
    fn the_hub_role_is_added_and_the_rest_stays() {
        let dir = std::env::temp_dir().join("hub");
        let mut m = machine(&["node"], "/old", "");
        m.node_projects = vec!["/p".into()];
        m.resume = Some(true);
        let taken = Taken {
            epoch: 2,
            file: dir.join("r.bin"),
            dir: dir.clone(),
            listen: "0.0.0.0:7443".into(),
            names: vec!["a".into(), "b".into(), "a".into()],
            ask: true,
        };
        let new = with_hub(m.clone(), &taken);
        assert_eq!(new.roles, ["node", "hub"]);
        assert_eq!(new.hub_names, ["a", "b"]);
        assert_eq!(
            (&new.hub_dir, new.hub_listen.as_str()),
            (&dir, "0.0.0.0:7443")
        );
        assert_eq!(
            (&new.node_projects, new.resume, new.ui),
            (&m.node_projects, m.resume, m.ui)
        );
        // Again: nothing doubles.
        assert_eq!(with_hub(new.clone(), &taken), new);
    }
}
