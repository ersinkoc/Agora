//! ADR-0151 Amendment B. Administrator bootstrap and the fixed systemd updater entry point.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agora_node::root_step::managed::{self, Phase, INBOX};
use agora_node::root_step::transaction::{self, Outcome, Preview, TransactionError};
use agora_platform::RootUpdateFiles;

use crate::Say;

const CONFIG: &str = "settings.json";
const PIN: &str = "release-key.pub";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Setup {
        uid: u32,
        baseline: PathBuf,
        channel: &'static str,
    },
    Repair {
        baseline: PathBuf,
    },
    Verify,
    Apply,
}

fn channel(text: &str) -> Option<&'static str> {
    match text {
        "stable" => Some("stable"),
        "preview" => Some("preview"),
        _ => None,
    }
}

fn account(uid: u64) -> Option<u32> {
    u32::try_from(uid)
        .ok()
        .filter(|uid| !matches!(*uid, 0 | 65535 | u32::MAX))
}

fn parse(args: &[OsString]) -> Option<Command> {
    match args.first()?.to_str()? {
        "verify" if args.len() == 1 => Some(Command::Verify),
        "repair" if args.len() == 2 => {
            let baseline = PathBuf::from(&args[1]);
            baseline
                .is_absolute()
                .then_some(Command::Repair { baseline })
        }
        "apply" if args.len() == 1 => Some(Command::Apply),
        "setup" if (3..=4).contains(&args.len()) => {
            let uid = account(args[1].to_str()?.parse().ok()?)?;
            let baseline = PathBuf::from(&args[2]);
            if !baseline.is_absolute() {
                return None;
            }
            let channel = match args.get(3) {
                Some(value) => channel(value.to_str()?)?,
                None => "stable",
            };
            Some(Command::Setup {
                uid,
                baseline,
                channel,
            })
        }
        _ => None,
    }
}

fn destination() -> &'static Path {
    Path::new(agora_protocol::ROOT_STEP_PROGRAM)
}

fn stage() -> Result<PathBuf, &'static str> {
    Ok(destination()
        .parent()
        .ok_or("root_update.setup")?
        .join(".root-update"))
}

fn release_target() -> Result<&'static str, &'static str> {
    agora_protocol::release::this_target()
        .map(|(target, _)| target)
        .ok_or("root_update.target")
}

fn configuration(uid: u32, channel: &str) -> serde_json::Value {
    serde_json::json!({"uid": uid, "channel": channel})
}

fn read_configuration(path: &Path) -> Result<(u32, &'static str), &'static str> {
    let bad = "root_update.settings";
    agora_platform::require_root_update_pin(path).map_err(|_| bad)?;
    let bytes = agora_platform::read_small_regular_file_no_follow(path, 1024).map_err(|_| bad)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| bad)?;
    let map = value.as_object().filter(|map| map.len() == 2).ok_or(bad)?;
    let uid = map
        .get("uid")
        .and_then(serde_json::Value::as_u64)
        .and_then(account)
        .ok_or(bad)?;
    let channel = map
        .get("channel")
        .and_then(serde_json::Value::as_str)
        .and_then(channel)
        .ok_or(bad)?;
    Ok((uid, channel))
}

fn put_once(path: &Path, contents: &[u8]) -> Result<(), &'static str> {
    let bad = "root_update.settings";
    match agora_platform::require_root_update_pin(path) {
        Ok(()) => {
            let have =
                agora_platform::read_small_regular_file_no_follow(path, 4096).map_err(|_| bad)?;
            if have == contents {
                Ok(())
            } else {
                Err(bad)
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            agora_platform::write_private_durable(path, contents).map_err(|_| bad)
        }
        Err(_) => Err(bad),
    }
}

fn established(uid: u32) -> Result<RootUpdateFiles, &'static str> {
    RootUpdateFiles::open(destination(), Path::new(INBOX), uid).map_err(|_| "root_update.open")
}

fn setup(uid: u32, baseline: &Path, channel: &str) -> Result<(), &'static str> {
    let target = release_target()?;
    agora_platform::prepare_root_update(destination(), Path::new(INBOX), uid)
        .map_err(|_| "root_update.setup")?;
    let files = established(uid)?;
    let config = files.staging().join(CONFIG);
    if config.symlink_metadata().is_ok() && read_configuration(&config)? != (uid, channel) {
        return Err("root_update.settings");
    }
    let pin = files.staging().join(PIN);
    put_once(&pin, agora_node::release::BUILT_IN_KEY.as_bytes())?;
    transaction::seed_baseline(&files, baseline, &pin, target, channel)
        .map_err(|error| error.code())?;
    let data =
        serde_json::to_vec(&configuration(uid, channel)).map_err(|_| "root_update.settings")?;
    put_once(&config, &data)?;
    let applied = transaction::applied_version(&files).map_err(|error| error.code())?;
    report(Some(&applied), Phase::Current {});
    drop(files);
    agora_platform::enable_root_update_units(uid).map_err(|_| "root_update.units")
}

fn repair(baseline: &Path) -> Result<String, &'static str> {
    let (uid, channel) = read_configuration(&stage()?.join(CONFIG))?;
    let files = established(uid)?;
    let pin = files.staging().join(PIN);
    let target = release_target()?;
    let scratch =
        crate::update::create_staging_dir(files.staging()).map_err(|_| "root_update.open")?;
    let repaired = transaction::repair_baseline(&files, baseline, &scratch, &pin, target, channel);
    let _ = std::fs::remove_dir_all(scratch);
    let version = repaired.map_err(|error| error.code())?;
    report(Some(&version), Phase::Current {});
    Ok(version)
}

fn verify() -> Result<Preview, &'static str> {
    let (uid, channel) = read_configuration(&stage()?.join(CONFIG))?;
    let files = established(uid)?;
    let pin = files.staging().join(PIN);
    let target = release_target()?;
    let scratch =
        crate::update::create_staging_dir(files.staging()).map_err(|_| "root_update.open")?;
    let checked = transaction::verify_only(&files, &scratch, &pin, target, channel);
    let _ = std::fs::remove_dir_all(scratch);
    checked.map_err(|error| error.code())
}

fn report(applied: Option<&str>, phase: Phase) {
    if managed::write_status(applied, phase).is_err() {
        eprintln!("root_update.write_status");
    }
}

fn apply() -> Result<(), &'static str> {
    let (uid, channel) = read_configuration(&stage()?.join(CONFIG))?;
    let files = established(uid)?;
    let pin = files.staging().join(PIN);
    let applied = transaction::applied_version(&files).ok();
    match transaction::apply_submitted_reporting(
        &files,
        &pin,
        release_target()?,
        channel,
        |applied, version| {
            report(
                Some(applied),
                Phase::Applying {
                    version: version.into(),
                },
            )
        },
    ) {
        Ok(Outcome::AlreadyInstalled { version }) => {
            report(Some(&version), Phase::Current {});
            println!("root_update.current {version}");
        }
        Ok(Outcome::NeedsRestart { version }) => {
            report(
                applied.as_deref(),
                Phase::RestartPending {
                    version: version.clone(),
                },
            );
            agora_platform::restart_root_updated_services()
                .map_err(|_| "root_update.restart_pending")?;
            transaction::record_restart(&files).map_err(|error| error.code())?;
            report(Some(&version), Phase::Current {});
            println!("root_update.restarted {version}");
        }
        Err(TransactionError::NoSubmission) => {
            if managed::read_status()
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            {
                if let Some(version) = &applied {
                    report(Some(version), Phase::Current {});
                }
            }
        }
        Err(error) => {
            let code = error.code();
            report(applied.as_deref(), Phase::Blocked { code: code.into() });
            return Err(code);
        }
    }
    Ok(())
}

/// F519250: whether a published release lies unclaimed while the updater's watcher is dead, so nothing installs it until an administrator
/// starts the updater. `false` also when this account cannot tell (no updater here, an inbox it cannot open).
fn release_stuck() -> bool {
    agora_platform::RootUpdateInbox::open(Path::new(INBOX))
        .and_then(|inbox| inbox.release_unclaimed())
        .unwrap_or(false)
        && !agora_platform::root_update_watcher_active()
}

/// F519250: the watcher can be active when a release is published and die on taking it up (systemd found no free inotify instance), so
/// `agora update` looks again for a moment after it: `true` once the release is stuck, `false` once it was claimed or the time is over.
pub(crate) fn stuck_after_publish() -> bool {
    becomes_stuck(
        std::time::Duration::from_secs(3),
        || {
            agora_platform::RootUpdateInbox::open(Path::new(INBOX))
                .and_then(|inbox| inbox.release_unclaimed())
                .unwrap_or(false)
        },
        agora_platform::root_update_watcher_active,
    )
}

fn becomes_stuck(
    within: std::time::Duration,
    unclaimed: impl Fn() -> bool,
    watcher_active: impl Fn() -> bool,
) -> bool {
    let until = std::time::Instant::now() + within;
    loop {
        if !unclaimed() {
            return false;
        }
        // Asked after the release was seen: a watcher that took it up meanwhile leaves none on the next look.
        if !watcher_active() && unclaimed() {
            return true;
        }
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// F519250: what `agora status` says of a service that runs the root-owned copy, when that copy is not the installed version: a
/// restart starts the same old copy again, only the root updater replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootCopy {
    /// The copy waits for the updater, which may be at work.
    Behind,
    /// The release waits and nothing takes it up ([`release_stuck`]).
    Stuck,
}

/// [`RootCopy`] for a running service's process `pid`: `None` when it does not run the root-owned copy, or that copy already is
/// `installed` (then a restart is all that is left).
pub(crate) fn root_copy_behind(pid: u32, installed: &str) -> Option<RootCopy> {
    let runs_it =
        agora_platform::process_program(pid).is_some_and(|program| program == destination());
    // The updater's own record of the version it installed last; one that cannot be read is not known to be the installed one.
    let applied = || {
        managed::read_status()
            .ok()
            .and_then(|(status, _)| status.applied)
    };
    if !runs_it || applied().as_deref() == Some(installed) {
        return None;
    }
    Some(if release_stuck() {
        RootCopy::Stuck
    } else {
        RootCopy::Behind
    })
}

pub(crate) fn doctor() -> Vec<agora_node::doctor::Check> {
    use agora_node::doctor::{Check, Status};
    use std::io::ErrorKind;

    let status = managed::read_status();
    let inbox = agora_platform::RootUpdateInbox::open(Path::new(INBOX));
    let mut checks = Vec::new();
    if (status.is_ok() || inbox.is_ok()) && !agora_platform::root_update_watcher_active() {
        checks.push(Check {
            // F519250: a release that waits for a dead watcher is not installed by anything until an administrator starts the updater.
            id: if inbox
                .as_ref()
                .is_ok_and(|inbox| inbox.release_unclaimed().unwrap_or(false))
            {
                "root-update-stuck"
            } else {
                "root-update-watcher"
            },
            status: Status::Warn,
            detail: "root_update.watcher_inactive".into(),
            args: Vec::new(),
        });
    }
    if let Err(error) = &inbox {
        if !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::Unsupported) || status.is_ok() {
            checks.push(Check {
                id: "root-update-inbox",
                status: Status::Warn,
                detail: "root_update.inbox_unwritable".into(),
                args: Vec::new(),
            });
        }
    }
    let (status, written) = match status {
        Ok(status) => status,
        Err(error)
            if inbox.is_err()
                && matches!(error.kind(), ErrorKind::NotFound | ErrorKind::Unsupported) =>
        {
            return checks;
        }
        Err(_) => {
            checks.push(Check {
                id: "root-update-status",
                status: Status::Warn,
                detail: "root_update.status_unavailable".into(),
                args: Vec::new(),
            });
            return checks;
        }
    };
    if let Some(version) = status.applied {
        checks.push(Check {
            id: "root-update-current",
            status: Status::Ok,
            detail: version,
            args: Vec::new(),
        });
    }
    // t-10452: `agora update` asks the updater only for the Agora folder the login services running the root copy run; when no such
    // service's folder can be read from its registration, it never asks, and says so here too.
    let running = crate::confinementcmd::services_running(
        &crate::servicecmd::registered_programs(),
        destination(),
    );
    if !running.is_empty()
        && crate::update::service_folder(&running, &crate::home(), agora_platform::service_home)
            == crate::update::ServiceFolder::Unknown
    {
        checks.push(Check {
            id: "root-update-service-folder",
            status: Status::Warn,
            detail: "root_update.service_folder_unknown".into(),
            args: Vec::new(),
        });
    }
    // Only an inbox known to be free lets `agora update` queue the release again; one that cannot be read is not known free.
    let inbox_free = inbox
        .as_ref()
        .is_ok_and(|inbox| inbox.submission_waiting().is_ok_and(|waiting| !waiting));
    if let Some((id, detail)) = phase_check(
        status.phase,
        written,
        std::time::SystemTime::now(),
        inbox_free,
    ) {
        checks.push(Check {
            id,
            status: Status::Warn,
            detail,
            args: Vec::new(),
        });
    }
    checks
}

/// The doctor check a reported phase stands for, if any. `inbox_free`: no claimed submission waits in the inbox.
fn phase_check(
    phase: Phase,
    written: std::time::SystemTime,
    now: std::time::SystemTime,
    inbox_free: bool,
) -> Option<(&'static str, String)> {
    Some(match phase {
        Phase::Current {} => return None,
        // t-8317: systemd ended the run that wrote this (or the machine stopped) before it reported again. A run stopped after its
        // claim leaves the submission waiting, and every publisher is refused as busy until an administrator starts the updater
        // again (or the machine restarts) and it takes that submission up. With the inbox free, `agora update --version` queues it.
        Phase::Applying { version } if managed::applying_expired(written, now) => {
            if inbox_free {
                ("root-update-applying-stopped", version)
            } else {
                ("root-update-applying-stopped-waiting", version)
            }
        }
        Phase::Applying { version } => ("root-update-applying", version),
        Phase::RestartPending { version } => ("root-update-restart-pending", version),
        Phase::Blocked { code } if code == "root_update.marker_blocked" => {
            ("root-update-marker-blocked", code)
        }
        Phase::Blocked { code } => ("root-update-blocked", code),
    })
}

pub(crate) fn run(args: &[OsString], say: &Say) -> ExitCode {
    let Some(command) = parse(args) else {
        say.err("cli-root-update-usage", &[]);
        return ExitCode::from(2);
    };
    if std::env::current_exe().ok().as_deref() != Some(destination()) {
        say.err("cli-root-update-program", &[]);
        return ExitCode::from(1);
    }
    let service = command == Command::Apply;
    let result = match command {
        Command::Setup {
            uid,
            baseline,
            channel,
        } => setup(uid, &baseline, channel).map(|()| {
            say.out("cli-root-update-setup-complete", &[]);
        }),
        Command::Repair { baseline } => repair(&baseline).map(|version| {
            say.out("cli-root-update-repaired", &[("version", version.into())]);
        }),
        Command::Verify => verify().map(|result| {
            let (key, version) = match result {
                Preview::AlreadyInstalled { version } => ("cli-root-update-current", version),
                Preview::WouldInstall { version } => ("cli-root-update-would-install", version),
                Preview::WouldRestart { version } => ("cli-root-update-would-restart", version),
            };
            say.out(key, &[("version", version.into())]);
        }),
        Command::Apply => apply(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => {
            if service {
                eprintln!("{code}");
            } else {
                say.err("cli-root-update-refused", &[("code", code.into())]);
            }
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_words(args: &[&str]) -> Option<Command> {
        parse(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    /// F519250: a release is stuck when it lies unclaimed and the watcher is dead, also when the watcher died on taking it up; one that
    /// is claimed, or that a living watcher has not claimed yet, is not.
    #[test]
    fn a_release_is_stuck_only_when_it_lies_there_and_the_watcher_is_dead() {
        use std::cell::Cell;
        use std::time::Duration;
        let ms = Duration::from_millis;
        assert!(!becomes_stuck(ms(0), || false, || false), "claimed");
        assert!(!becomes_stuck(ms(150), || true, || true), "still watched");
        assert!(becomes_stuck(ms(0), || true, || false));
        // The watcher lives at the first look and is dead at the second.
        let looks = Cell::new(0);
        let dies = || {
            looks.set(looks.get() + 1);
            looks.get() < 2
        };
        assert!(becomes_stuck(Duration::from_secs(5), || true, dies));
        // Claimed between the two questions of one look: the updater is at work.
        let asked = Cell::new(0);
        let claimed = || {
            asked.set(asked.get() + 1);
            asked.get() < 2
        };
        assert!(!becomes_stuck(ms(0), claimed, || false));
    }

    #[test]
    fn doctor_tells_an_apply_that_stopped_from_one_that_runs() {
        use std::time::{Duration, SystemTime};

        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let second = Duration::from_secs(1);
        let limit = managed::APPLYING_EXPIRES;
        let applying = || Phase::Applying {
            version: "0.3.86".into(),
        };
        let running = Some(("root-update-applying", "0.3.86".to_owned()));
        let stopped = Some(("root-update-applying-stopped", "0.3.86".to_owned()));
        let waiting = Some(("root-update-applying-stopped-waiting", "0.3.86".to_owned()));
        // Inside the unit's start timeout, at the start timeout, and until systemd's stop timeout has passed: a run may still hold it.
        for age in [
            Duration::ZERO,
            Duration::from_secs(agora_platform::ROOT_UPDATE_APPLY_TIMEOUT_SECS) + second,
            limit - second,
            limit,
        ] {
            for free in [true, false] {
                assert_eq!(
                    phase_check(applying(), now - age, now, free),
                    running,
                    "{age:?}"
                );
            }
        }
        // A stopped run's claimed submission blocks `agora update`, so only a free inbox gets that advice.
        for age in [limit + second, Duration::from_secs(86_400)] {
            assert_eq!(
                phase_check(applying(), now - age, now, true),
                stopped,
                "{age:?}"
            );
            assert_eq!(
                phase_check(applying(), now - age, now, false),
                waiting,
                "{age:?}"
            );
        }
        // A clock that went back never makes a fresh report look old.
        assert_eq!(
            phase_check(applying(), now + limit * 2, now, false),
            running
        );
        // Only the applying phase is a run in progress; the others wait for the person whatever their age.
        let old = now - Duration::from_secs(86_400);
        assert_eq!(
            phase_check(
                Phase::RestartPending {
                    version: "0.3.86".into()
                },
                old,
                now,
                false
            ),
            Some(("root-update-restart-pending", "0.3.86".to_owned()))
        );
        assert_eq!(phase_check(Phase::Current {}, old, now, true), None);
    }

    #[test]
    fn root_step_service_only_accepts_its_fixed_verb() {
        assert_eq!(parse_words(&["apply"]), Some(Command::Apply));
        assert_eq!(parse_words(&["verify"]), Some(Command::Verify));
        assert!(parse_words(&["apply", "--key", "/tmp/key"]).is_none());
        assert!(parse_words(&["verify", "--inbox", "/tmp/inbox"]).is_none());
        assert!(parse_words(&["repair", "relative"]).is_none());
        let baseline = std::env::temp_dir().join("signed");
        let args = ["repair".into(), baseline.clone().into_os_string()];
        assert_eq!(parse(&args), Some(Command::Repair { baseline }));
    }

    #[test]
    fn setup_checks_uid_channel_and_absolute_baseline_path() {
        let baseline = std::env::temp_dir().join("signed");
        let args = [
            "setup".into(),
            "1000".into(),
            baseline.clone().into_os_string(),
        ];
        let expected = Command::Setup {
            uid: 1000,
            baseline,
            channel: "stable",
        };
        assert_eq!(parse(&args), Some(expected));
        for args in [
            ["setup", "0", "/tmp/signed", "stable"],
            ["setup", "65535", "/tmp/signed", "stable"],
            ["setup", "1000", "relative", "stable"],
            ["setup", "1000", "/tmp/signed", "nightly"],
        ] {
            assert!(parse_words(&args).is_none());
        }
    }
}
