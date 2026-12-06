//! ADR-0086 Amendment C (t-2320): the hub CLI's direct writers (`agora hub user add|role|remove`, `agora hub user grant|revoke`,
//! `agora hub devices forget`) write `hub.db` themselves. Once a write is committed they ask the running hub, if there is one, to carry
//! it to a standby at once and wait at most its 2 s (`StandbyFlush`). The change stands whatever the answer: the exit code is never
//! changed by it.
//!
//! The running hub is found and signed in to as `agora pair` does: `<hub dir>/listen` (dialled on loopback when the hub bound every
//! address), `ca.pem` as the pin and the scripts' token, each read as a regular file of bounded size, never through a link. Without a
//! `listen` file, or with the connection refused, no hub runs: nothing waited, and the standby gets the change once the hub runs and
//! feeds it. It never dials a default address, so a command on another hub folder never reaches the hub of this machine's own folder.

use std::path::Path;
use std::time::Duration;

use agora_i18n::key;
use agora_protocol::v1::{self, command_ok, command_request::Command};
use agora_tui::client::{ClientError, Hub, Session};

use crate::Say;

/// The whole request's bound: the hub answers within its 2 s wait, plus the sign-in on loopback.
const WAIT: Duration = Duration::from_secs(10);

/// How long the check that something listens may take.
const DIAL: Duration = Duration::from_secs(1);

/// Whether a failed dial to `addr` means no hub is there. A refusal does. So does a dial to this machine's own loopback that runs out
/// of time: a hub here answers loopback at once, while Windows reports a refused loopback connection only after its retries (about
/// 2 s, longer than [`DIAL`]), so there a stopped hub reads as a time-out (measured on WHITE). A time-out to another address may be a
/// slow hub, and is not called "not running".
fn no_hub_answers(kind: std::io::ErrorKind, addr: &std::net::SocketAddr) -> bool {
    kind == std::io::ErrorKind::ConnectionRefused
        || (kind == std::io::ErrorKind::TimedOut && addr.ip().is_loopback())
}

/// Why the running hub was not asked (each is said in its own words; the change stands).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotAsked {
    /// The hub folder holds no token or certificate to sign in with.
    NoCredentials,
    /// Something answers at the hub's address but is not this hub (its certificate does not match `ca.pem`), or spoke something else.
    NotThisHub,
    /// The hub refused the folder's token.
    TokenRefused,
    /// The hub is older than this command and does not know `StandbyFlush`.
    OlderHub,
    /// Any other refusal or failure: its error code.
    Failed(String),
}

/// What the running hub said, or why it was not asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Flushed {
    /// No hub runs on this folder (no `listen` file, or the connection was refused).
    NotRunning,
    NotAsked(NotAsked),
    /// The hub's answer.
    Answered(v1::StandbyFlushOutcome),
}

fn hub_file(path: &Path, max: u64) -> Option<String> {
    agora_platform::read_small_regular_file_no_follow(path, max)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
}

/// Whether a refusal says the hub does not know the command: an older hub decodes `StandbyFlush` as a request without a command, which
/// it refuses as an invalid message or routes to the empty machine id.
fn older_hub(e: &v1::ErrorInfo) -> bool {
    let param = |k: &str| match e.params.get(k).and_then(|p| p.value.as_ref()) {
        Some(v1::param_value::Value::Str(s)) => Some(s.as_str()),
        _ => None,
    };
    match e.code.as_str() {
        "protocol.invalid_message" => param("field") == Some("command"),
        "node.unknown" | "node.offline" => param("node_id") == Some(""),
        _ => false,
    }
}

/// Asks the hub of `dir` to flush `action` to its standbys and wait.
pub(crate) fn flush(dir: &Path, action: v1::StandbyFlushAction) -> Flushed {
    let Some(addr) =
        hub_file(&dir.join(super::LISTEN_FILE), 256).and_then(|l| super::local_dial_addr(l.trim()))
    else {
        return Flushed::NotRunning;
    };
    // A refused connection is no hub; anything that fails past here is a hub that answers, and is never called "not running".
    if let Ok(a) = addr.parse::<std::net::SocketAddr>() {
        if let Err(e) = std::net::TcpStream::connect_timeout(&a, DIAL) {
            if no_hub_answers(e.kind(), &a) {
                return Flushed::NotRunning;
            }
        }
    }
    let token = hub_file(&dir.join("token"), 4096).map(|t| t.trim().to_string());
    let ca_pem = hub_file(&dir.join("ca.pem"), 64 * 1024);
    let (Some(token), Some(ca_pem)) = (token, ca_pem) else {
        return Flushed::NotAsked(NotAsked::NoCredentials);
    };
    let mut session = match Session::connect(&Hub { addr, ca_pem }, &token) {
        Ok(s) => s,
        Err(ClientError::Refused) => return Flushed::NotAsked(NotAsked::TokenRefused),
        Err(_) => return Flushed::NotAsked(NotAsked::NotThisHub),
    };
    let no_welcome = session.person_role() == v1::PersonRole::Unspecified;
    match session.command_info(
        "",
        Command::StandbyFlush(v1::StandbyFlush {
            action: action as i32,
        }),
        WAIT,
    ) {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::StandbyFlushResult(r)),
        }) => match v1::StandbyFlushOutcome::try_from(r.outcome) {
            Ok(o) if o != v1::StandbyFlushOutcome::Unspecified => Flushed::Answered(o),
            _ => Flushed::NotAsked(NotAsked::Failed("protocol.invalid_message".into())),
        },
        Ok(_) => Flushed::NotAsked(NotAsked::Failed("protocol.invalid_message".into())),
        Err(e) if older_hub(&e) => Flushed::NotAsked(NotAsked::OlderHub),
        // A token the hub does not take opens no session: the hub treats the peer as an enrollment, sends no `Welcome` and closes, so
        // the connection is gone by the request. A hub that took the token says the role first (ADR-0106).
        Err(e) if e.code == "client.unreachable" && no_welcome => {
            Flushed::NotAsked(NotAsked::TokenRefused)
        }
        Err(e) => Flushed::NotAsked(NotAsked::Failed(e.code)),
    }
}

/// After a committed write: asks the hub and says one line. Never changes the command's exit code.
pub(crate) fn after_write(say: &Say, dir: &Path, action: v1::StandbyFlushAction) {
    use v1::StandbyFlushOutcome as O;
    match flush(dir, action) {
        Flushed::NotRunning => say.out(key!("cli-standby-flush-no-hub"), &[]),
        Flushed::Answered(O::Replicated) => say.out(key!("cli-standby-flush-replicated"), &[]),
        Flushed::Answered(O::NoStandby) => say.out(key!("cli-standby-flush-no-standby"), &[]),
        Flushed::Answered(_) => say.err(key!("cli-standby-flush-not-replicated"), &[]),
        Flushed::NotAsked(NotAsked::NoCredentials) => {
            say.err(key!("cli-standby-flush-no-credentials"), &[])
        }
        Flushed::NotAsked(NotAsked::NotThisHub) => {
            say.err(key!("cli-standby-flush-not-this-hub"), &[])
        }
        Flushed::NotAsked(NotAsked::TokenRefused) => {
            say.err(key!("cli-standby-flush-token-refused"), &[])
        }
        Flushed::NotAsked(NotAsked::OlderHub) => say.err(key!("cli-standby-flush-older-hub"), &[]),
        Flushed::NotAsked(NotAsked::Failed(code)) => {
            say.err(key!("cli-standby-flush-failed"), &[("reason", code.into())])
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agora-flush-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A refusal is no hub anywhere; a time-out is no hub only on loopback (Windows' late refusal), never elsewhere.
    #[test]
    fn a_loopback_time_out_is_no_hub_and_a_remote_one_is_not_decided() {
        use std::io::ErrorKind::{ConnectionRefused, TimedOut};
        let local: std::net::SocketAddr = "127.0.0.1:7444".parse().unwrap();
        let local6: std::net::SocketAddr = "[::1]:7444".parse().unwrap();
        let remote: std::net::SocketAddr = "192.0.2.7:7444".parse().unwrap();
        assert!(no_hub_answers(ConnectionRefused, &local));
        assert!(no_hub_answers(ConnectionRefused, &remote));
        assert!(no_hub_answers(TimedOut, &local));
        assert!(no_hub_answers(TimedOut, &local6));
        assert!(!no_hub_answers(TimedOut, &remote));
        assert!(!no_hub_answers(
            std::io::ErrorKind::PermissionDenied,
            &local
        ));
    }

    /// No `listen` file, or nothing listening at its address: no hub runs, never a hub that failed.
    #[test]
    fn no_running_hub_is_not_running() {
        let d = scratch("none");
        assert_eq!(
            flush(&d, v1::StandbyFlushAction::UserAdd),
            Flushed::NotRunning
        );
        // A port nobody listens on (bound, then let go).
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        std::fs::write(
            d.join(super::super::LISTEN_FILE),
            format!("127.0.0.1:{port}\n"),
        )
        .unwrap();
        assert_eq!(
            flush(&d, v1::StandbyFlushAction::UserAdd),
            Flushed::NotRunning
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Something listens but the folder has nothing to sign in with: said as such, never "not running".
    #[test]
    fn a_listener_without_credentials_is_not_asked() {
        let d = scratch("creds");
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        std::fs::write(
            d.join(super::super::LISTEN_FILE),
            l.local_addr().unwrap().to_string(),
        )
        .unwrap();
        assert_eq!(
            flush(&d, v1::StandbyFlushAction::DeviceForget),
            Flushed::NotAsked(NotAsked::NoCredentials)
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An older hub's refusals of a request it cannot decode are told apart from every other refusal.
    #[test]
    fn an_older_hubs_refusal_is_recognised() {
        let e = |code: &str, k: &str, v: &str| v1::ErrorInfo {
            code: code.into(),
            params: [(
                k.to_string(),
                v1::ParamValue {
                    value: Some(v1::param_value::Value::Str(v.into())),
                },
            )]
            .into(),
        };
        assert!(older_hub(&e(
            "protocol.invalid_message",
            "field",
            "command"
        )));
        assert!(older_hub(&e("node.unknown", "node_id", "")));
        assert!(!older_hub(&e(
            "protocol.invalid_message",
            "field",
            "action"
        )));
        assert!(!older_hub(&e("auth.forbidden", "action", "StandbyFlush")));
        assert!(!older_hub(&e("node.offline", "node_id", "laptop")));
    }
}
