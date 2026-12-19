//! ADR-0196 (B): `agora open-url ADDRESS`, run by a program inside an agent that wants to open an address in a browser (through
//! `BROWSER` and the opener shims the node sets, or by hand). It asks the agent's own node, on the agent's socket with its run's token
//! (`AGORA_OPEN_URL_SOCKET`, `AGORA_OPEN_URL_TOKEN`, or the report pair on older nodes), to offer the address in the window; nothing is opened on this machine. Exit 0: offered;
//! 1: refused or no answer, with the reason on standard error, so an opener can fall back; 2: not one address.

use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_i18n::key;
use serde_json::{json, Value};

use crate::Say;

/// How long the node may take to answer.
const BUDGET: Duration = Duration::from_secs(2);

/// The reasons of `open_url.refused` this build has a sentence for; any other is said as `other`.
const REASONS: [&str; 6] = ["address", "rate", "token", "process", "disabled", "expired"];

/// The line sent: the run's token and the address, nothing else.
fn line(token: &str, url: &str) -> String {
    let mut text = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": agora_node::mesh_server::OPEN_URL_METHOD,
        "params": {"token": token, "url": url},
    })
    .to_string();
    text.push('\n');
    text
}

/// What the node's answer says: `Ok` when offered, else the reason of the refusal (`other` for one this build does not know, an answer
/// that is not one, or none).
fn outcome(answer: Option<&[u8]>) -> Result<(), &'static str> {
    let v: Value = answer
        .and_then(|a| serde_json::from_slice(a).ok())
        .ok_or("unreachable")?;
    if v.get("result").and_then(|r| r.get("offered")) == Some(&Value::Bool(true)) {
        return Ok(());
    }
    let data = v.get("error").and_then(|e| e.get("data"));
    let code = data.and_then(|d| d.get("code")).and_then(Value::as_str);
    if code != Some(agora_protocol::ErrorCode::OpenUrlRefused.as_str()) {
        return Err("other");
    }
    let reason = data.and_then(|d| d.get("reason")).and_then(Value::as_str);
    Err(REASONS
        .into_iter()
        .find(|r| Some(*r) == reason)
        .unwrap_or("other"))
}

fn run(say: &Say, args: &[String]) -> u8 {
    let [url] = args else {
        say.err(key!("cli-open-url-usage"), &[]);
        return 2;
    };
    use agora_node::supervisor::{
        OPEN_URL_SOCKET_ENV, OPEN_URL_TOKEN_ENV, REPORT_SOCKET_ENV, REPORT_TOKEN_ENV,
    };
    // Never combine fields from different pairs or fall back on a partial installation.
    let (socket, token) = match (
        std::env::var_os(OPEN_URL_SOCKET_ENV),
        std::env::var_os(OPEN_URL_TOKEN_ENV),
    ) {
        (None, None) => (
            std::env::var_os(REPORT_SOCKET_ENV),
            std::env::var_os(REPORT_TOKEN_ENV),
        ),
        pair => pair,
    };
    let socket = socket.filter(|value| !value.is_empty());
    let token = token
        .and_then(|value| value.into_string().ok())
        .filter(|value| !value.is_empty());
    let (Some(socket), Some(token)) = (socket, token) else {
        say.err(key!("cli-open-url-no-agent"), &[]);
        return 1;
    };
    let answer = crate::reportcmd::exchange(
        Path::new(&socket),
        &line(&token, url),
        Instant::now() + BUDGET,
    );
    match outcome(answer.as_deref()) {
        Ok(()) => 0,
        Err("unreachable") => {
            say.err(key!("cli-open-url-unreachable"), &[]);
            1
        }
        Err(reason) => {
            say.err(key!("open_url-refused"), &[("reason", reason.into())]);
            1
        }
    }
}

/// The command.
pub(crate) fn open_url(say: &Say, args: impl Iterator<Item = std::ffi::OsString>) -> ExitCode {
    let Ok(args) = args
        .map(std::ffi::OsString::into_string)
        .collect::<Result<Vec<_>, _>>()
    else {
        say.err(key!("open_url-refused"), &[("reason", "address".into())]);
        return ExitCode::FAILURE;
    };
    ExitCode::from(run(say, &args))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn the_line_carries_the_token_and_the_address_alone() {
        let v: Value =
            serde_json::from_str(line("tok", "https://example.com/a?b").trim_end()).unwrap();
        assert_eq!(v["method"], "agora/open_url");
        assert_eq!(
            v["params"],
            json!({"token": "tok", "url": "https://example.com/a?b"})
        );
    }

    #[test]
    fn the_answer_is_offered_or_a_known_reason() {
        assert_eq!(
            outcome(Some(
                br#"{"jsonrpc":"2.0","id":1,"result":{"offered":true}}"#
            )),
            Ok(())
        );
        let refused = |reason: &str| {
            format!(
                r#"{{"jsonrpc":"2.0","id":1,"error":{{"code":-32001,"message":"","data":{{"code":"open_url.refused","reason":"{reason}"}}}}}}"#
            )
        };
        for reason in REASONS {
            assert_eq!(outcome(Some(refused(reason).as_bytes())), Err(reason));
        }
        assert_eq!(
            outcome(Some(refused("\\u001b[2J").as_bytes())),
            Err("other")
        );
        assert_eq!(
            outcome(Some(br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32001,"message":"","data":{"code":"mesh.outside_agent"}}}"#)),
            Err("other")
        );
        assert_eq!(outcome(Some(b"not json")), Err("unreachable"));
        assert_eq!(outcome(None), Err("unreachable"));
    }
}
