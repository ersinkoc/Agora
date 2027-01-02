//! `agora hub standby allow|withdraw MACHINE | list` (ADR-0086 Amendment B, t-947): the owner's permission for a machine to keep a standby
//! copy of the hub, given or withdrawn from the hub's machine. The running hub drafts the grant (its group, the next serial), this
//! machine's terminal key (`tui-device.p8`, which must be one of the owner's own devices) signs it, and the hub checks and keeps it; the
//! hub never signs one. `list` reads the grants the hub keeps.

use std::process::ExitCode;
use std::time::Duration;

use agora_i18n::{key, Arg};
use agora_protocol::v1::{self, command_ok, command_request::Command};
use agora_tui::client::{Hub, Session};

use crate::hubcli::{hub_dir, own_hub_addr, DEFAULT_LISTEN};
use crate::{home, Opts, Say};

const WAIT: Duration = Duration::from_secs(15);

pub fn hub_standby(say: &Say, o: &Opts) -> ExitCode {
    let args: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["list"] => list(say, o),
        [verb @ ("allow" | "withdraw"), machine] => set(say, o, *verb == "allow", machine),
        _ => {
            say.bad_arguments();
            ExitCode::from(2)
        }
    }
}

/// Why a command's own connection to the hub failed, in the person's words.
pub(crate) fn client_reason(say: &Say, e: agora_tui::client::ClientError) -> String {
    use agora_tui::client::ClientError;
    let id = match e {
        ClientError::Unreachable => key!("cli-client-unreachable"),
        ClientError::NoRoute => key!("cli-client-no-route"),
        ClientError::Refused => key!("cli-client-refused"),
        ClientError::TooMany => key!("cli-client-too-many"),
    };
    say.text(id, &[])
}

/// The running hub, as its owner (the hub folder's token), as `agora pair` connects.
pub(crate) fn connect(say: &Say, o: &Opts) -> Result<Session, ExitCode> {
    let dir = hub_dir(o);
    // Read as `agora hub` reads its own files: a regular file of the hub folder, never through a link.
    let read = |name: &str, max: u64| {
        agora_platform::read_small_regular_file_no_follow(&dir.join(name), max)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let (Some(token), Some(ca_pem)) = (
        read("token", 4096).map(|t| t.trim().to_string()),
        read("ca.pem", 64 * 1024),
    ) else {
        say.err(
            key!("cli-standby-no-hub"),
            &[("dir", dir.display().to_string().into())],
        );
        return Err(ExitCode::from(1));
    };
    let addr = own_hub_addr(&dir).unwrap_or_else(|| DEFAULT_LISTEN.to_string());
    Session::connect(&Hub { addr, ca_pem }, &token).map_err(|e| {
        say.err(
            key!("cli-hub-failed"),
            &[("reason", client_reason(say, e).into())],
        );
        ExitCode::from(1)
    })
}

fn set(say: &Say, o: &Opts, allowed: bool, machine: &str) -> ExitCode {
    // This machine's terminal key, never made here: it must already be one of the owner's devices (the hub checks).
    let Some(device) =
        agora_platform::read_small_regular_file_no_follow(&home().join("tui-device.p8"), 64 * 1024)
            .ok()
            .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
    else {
        say.err(key!("cli-standby-no-key"), &[]);
        return ExitCode::from(1);
    };
    let mut session = match connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let draft = Command::StandbyGrantDraft(v1::StandbyGrantDraft {
        node_id: machine.to_string(),
        allowed,
    });
    let mut grant = match session.command_info("", draft, WAIT) {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::StandbyGrantDraft(r)),
        }) => match r.grant {
            Some(g) => g,
            None => return failed(say, "no grant in the draft"),
        },
        Ok(_) => return failed(say, "unexpected answer"),
        Err(e) => {
            say.remote_error(&e);
            return ExitCode::from(1);
        }
    };
    grant.signer_device_id = device.id.clone();
    let Some(signature) = device.sign(&agora_protocol::standby_grant::signed_message(&grant))
    else {
        return failed(say, "the terminal key could not sign");
    };
    grant.signature = signature;
    let serial = grant.serial;
    match session.command_info(
        "",
        Command::StandbyGrantSet(v1::StandbyGrantSet { grant: Some(grant) }),
        WAIT,
    ) {
        Ok(_) => {
            say.out(
                if allowed {
                    key!("cli-standby-allowed")
                } else {
                    key!("cli-standby-withdrawn")
                },
                &[
                    ("machine", machine.into()),
                    (
                        "serial",
                        Arg::Num(i64::try_from(serial).unwrap_or(i64::MAX)),
                    ),
                ],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.remote_error(&e);
            ExitCode::from(1)
        }
    }
}

fn failed(say: &Say, reason: &str) -> ExitCode {
    say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
    ExitCode::from(1)
}

/// The grants the hub took, one line per machine (from its log): given or withdrawn, in force or not (its signer still one of the owner's
/// devices that is not revoked, the machine's certificates without a gap since), the serial and the signing device.
fn list(say: &Say, o: &Opts) -> ExitCode {
    let path = hub_dir(o).join("hub.db");
    let store = match agora_hub::store::SqliteStore::open(&path) {
        Ok(s) => s,
        Err(e) => return failed(say, &e.to_string()),
    };
    let grants: Vec<agora_hub::standby::Kept> = match agora_hub::projection::View::rebuild(&store) {
        Ok((view, _)) => view.standby_grants.into_values().collect(),
        Err(e) => return failed(say, &e.to_string()),
    };
    if grants.is_empty() {
        say.out(key!("cli-standby-none"), &[]);
        return ExitCode::SUCCESS;
    }
    let owners = agora_hub::devices::Devices::new(&store)
        .list_for("owner")
        .unwrap_or_default();
    let now = agora_hub::server::now_ms();
    for k in grants {
        let g = &k.grant;
        let key = owners
            .iter()
            .find(|d| d.device_id == g.signer_device_id && d.revoked_ms == 0)
            .map(|d| d.public_key.clone());
        let certificates = agora_hub::standby::certificates(&store, &g.node_id).unwrap_or_default();
        let in_force = agora_hub::standby::in_force(&k, key.as_deref(), &certificates, now);
        let id = match (g.allowed, in_force) {
            (true, true) => key!("cli-standby-line-allowed"),
            (true, false) => key!("cli-standby-line-ended"),
            (false, _) => key!("cli-standby-line-withdrawn"),
        };
        say.out(
            id,
            &[
                ("machine", g.node_id.clone().into()),
                (
                    "serial",
                    Arg::Num(i64::try_from(g.serial).unwrap_or(i64::MAX)),
                ),
                ("device", g.signer_device_id.clone().into()),
            ],
        );
    }
    ExitCode::SUCCESS
}
