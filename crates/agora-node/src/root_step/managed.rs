//! ADR-0151 Amendment B. Local publication and the protected updater's report.

use std::{
    io,
    path::Path,
    time::{Duration, SystemTime},
};

use super::{signed_release::asset_name, transaction::assets};

pub const INBOX: &str = "/var/lib/agora-root-update/inbox";
const STATUS: &str = "/var/lib/agora-root-update/status.json";
const MAX_STATUS_BYTES: u64 = 512;
/// The longest an applying phase can belong to a running updater: systemd stops `agora-root-step.service` after its start
/// timeout and kills it after the stop timeout. The unit sets none, so this assumes systemd's default `DefaultTimeoutStopSec` of
/// 90 s; a larger one set by the administrator only makes doctor call a run that is still being stopped stopped. An older phase
/// was left by a run that stopped.
pub const APPLYING_EXPIRES: Duration =
    Duration::from_secs(agora_platform::ROOT_UPDATE_APPLY_TIMEOUT_SECS + 90);

#[derive(Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub applied: Option<String>,
    pub phase: Phase,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum Phase {
    Current {},
    Applying { version: String },
    RestartPending { version: String },
    Blocked { code: String },
}

fn stable_code(code: &str) -> bool {
    matches!(
        code,
        "root_update.read_state"
            | "root_update.write_state"
            | "root_update.read_program"
            | "root_update.submission"
            | "root_update.marker_blocked"
            | "root_update.replace"
            | "root_update.manifest"
            | "root_update.too_large"
            | "root_update.signature"
            | "root_update.invalid_record"
            | "root_update.unexpected_program"
            | "root_update.in_progress"
            | "root_update.downgrade"
            | "root_update.conflicting_digest"
    )
}

impl Status {
    fn valid(&self) -> bool {
        let applied = self.applied.as_deref();
        if applied.is_some_and(|version| !agora_protocol::release::version_shape(version)) {
            return false;
        }
        match &self.phase {
            Phase::Current {} => applied.is_some(),
            Phase::Applying { version } | Phase::RestartPending { version } => {
                agora_protocol::release::version_shape(version)
                    && applied.is_some_and(|floor| agora_protocol::release::newer(version, floor))
            }
            Phase::Blocked { code } => stable_code(code),
        }
    }
}

fn decode(bytes: &[u8]) -> io::Result<Status> {
    let status: Status = serde_json::from_slice(bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    if !status.valid() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(status)
}

/// The last report and when the updater wrote it.
pub fn read_status() -> io::Result<(Status, SystemTime)> {
    let (bytes, written) =
        agora_platform::read_root_update_status(Path::new(STATUS), MAX_STATUS_BYTES)?;
    Ok((decode(&bytes)?, written))
}

/// Whether an applying phase written at `written` is older than any run of the updater can be at `now`. A report from the
/// future (the clock went back) is not.
pub fn applying_expired(written: SystemTime, now: SystemTime) -> bool {
    now.duration_since(written)
        .is_ok_and(|age| age > APPLYING_EXPIRES)
}

pub fn write_status(applied: Option<&str>, phase: Phase) -> io::Result<()> {
    let status = Status {
        applied: applied.map(str::to_owned),
        phase,
    };
    if !status.valid() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = serde_json::to_vec(&status).map_err(|_| io::ErrorKind::InvalidData)?;
    agora_platform::write_root_update_status(Path::new(STATUS), &bytes)
}

pub fn publish(
    inbox: agora_platform::RootUpdateInbox,
    source: &Path,
    target: &str,
) -> io::Result<()> {
    let asset = asset_name(target).map_err(|_| io::ErrorKind::InvalidInput)?;
    inbox.publish(source, &assets(&asset))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn managed_status_accepts_only_known_codes_and_ordered_versions() {
        let version = "0.3.79".to_owned();
        for phase in [
            Phase::Current {},
            Phase::Applying {
                version: "0.3.80".into(),
            },
            Phase::RestartPending {
                version: "0.3.80".into(),
            },
            Phase::Blocked {
                code: "root_update.marker_blocked".into(),
            },
        ] {
            let status = Status {
                applied: Some(version.clone()),
                phase,
            };
            let encoded = serde_json::to_vec(&status).unwrap();
            assert_eq!(decode(&encoded).unwrap(), status);
        }
        for bytes in [
            br#"{"applied":"0.3.79","phase":{"state":"blocked","code":"inbox-supplied prose"}}"#
                .as_slice(),
            br#"{"applied":"0.3.79","phase":{"state":"restart_pending","version":"0.3.78"}}"#,
            br#"{"applied":"0.3.79","phase":{"state":"current","unexpected":"field"}}"#,
        ] {
            assert!(decode(bytes).is_err());
        }
    }
}
