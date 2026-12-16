//! ADR-0151 Amendment B. Administrator bootstrap and the fixed systemd updater entry point.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agora_node::root_step::transaction::{self, Outcome, Preview, TransactionError};
use agora_platform::RootUpdateFiles;

use crate::Say;

const INBOX: &str = "/var/lib/agora-root-update/inbox";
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
    repaired.map_err(|error| error.code())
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

fn apply() -> Result<(), &'static str> {
    let (uid, channel) = read_configuration(&stage()?.join(CONFIG))?;
    let files = established(uid)?;
    let pin = files.staging().join(PIN);
    match transaction::apply_submitted(&files, &pin, release_target()?, channel) {
        Ok(Outcome::AlreadyInstalled { version }) => println!("root_update.current {version}"),
        Ok(Outcome::NeedsRestart { version }) => {
            agora_platform::restart_root_updated_services()
                .map_err(|_| "root_update.restart_pending")?;
            transaction::record_restart(&files).map_err(|error| error.code())?;
            println!("root_update.restarted {version}");
        }
        Err(TransactionError::NoSubmission) => {}
        Err(error) => return Err(error.code()),
    }
    Ok(())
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
