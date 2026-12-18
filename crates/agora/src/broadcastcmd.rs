//! ADR-0192. The CLI and terminal console share the owner's command and its result.
use crate::{Opts, Say};
use agora_i18n::key;
use agora_protocol::v1::{self, command_ok, command_request::Command};
use agora_tui::client::Session;
use std::io::IsTerminal;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) mod input;
use input::Draft;

pub(crate) fn available(session: &Session) -> bool {
    session.person_role() == v1::PersonRole::Owner
        && session.supports(agora_protocol::handshake::MESH_BROADCAST_V1)
}

fn post(draft: &Draft, body: String, now_ms: u64) -> v1::BroadcastPost {
    v1::BroadcastPost {
        scope: Some(v1::BroadcastScope {
            project_ids: draft.projects.clone(),
            node_ids: draft.machines.clone(),
            kinds: draft.kinds.clone(),
        }),
        body,
        wake: draft.wake,
        deadline_ms: draft.keep_ms.map_or(0, |ms| now_ms.saturating_add(ms)),
    }
}

pub(crate) fn send(
    say: &Say,
    session: &mut Session,
    draft: &Draft,
    body: String,
) -> Result<String, String> {
    if !available(session) {
        return Err(say.text(key!("cli-everyone-unavailable"), &[]));
    }
    let mut bytes = [0u8; 16];
    let failed = || say.text(key!("cli-everyone-unconfirmed"), &[]);
    getrandom::getrandom(&mut bytes).map_err(|_| failed())?;
    let id = u128::from_be_bytes(bytes);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| failed())?
        .as_millis() as u64;
    let result = session.command_with_key(
        "",
        Command::BroadcastPost(post(draft, body, now)),
        format!("{id:032x}"),
        Duration::from_secs(10),
    );
    match result {
        Ok(v1::CommandOk {
            result: Some(command_ok::Result::BroadcastPosted(r)),
        }) => Ok(say.text(
            key!("cli-everyone-counts"),
            &[
                ("agents", i64::from(r.delivered_to).into()),
                ("machines", i64::from(r.waiting_nodes).into()),
            ],
        )),
        Err(e) if e.code != "client.unreachable" => Err(refused_text(say, &e)),
        _ => Err(failed()),
    }
}

/// The most messages to everyone that wait for offline machines at once (ADR-0192 section 3): a refusal naming it is the queue's.
const WAITING_CAP: i64 = 32;

/// t-10721: the hub's refusal of a message to everyone, in its own words. `rate.limited` is either the person's rate (one a minute,
/// six an hour, `limit` 6) or the queue for offline machines (`limit` 32); the generic text ("changes in a minute") fits neither. The
/// rate's refusal says when to try again (`retry_after_s`); an older hub's, without it, says only that.
fn refused_text(say: &Say, e: &v1::ErrorInfo) -> String {
    if e.code != "rate.limited" {
        return say.remote_error_text(e);
    }
    let int = |k: &str| match e.params.get(k).and_then(|v| v.value.as_ref()) {
        Some(v1::param_value::Value::Int(i)) => Some(*i),
        _ => None,
    };
    let limit = int("limit");
    let message = match (limit, int("retry_after_s")) {
        (Some(WAITING_CAP), _) => say.text(
            key!("cli-everyone-queue-full"),
            &[("limit", WAITING_CAP.into())],
        ),
        (_, wait) => {
            // The person's rate: six an hour unless the hub said otherwise.
            let limit = ("limit", limit.unwrap_or(6).into());
            match wait {
                Some(s) if s >= 60 => say.text(
                    key!("cli-everyone-rate-minutes"),
                    &[limit, ("minutes", ((s + 59) / 60).into())],
                ),
                Some(s) if s > 0 => say.text(
                    key!("cli-everyone-rate-seconds"),
                    &[limit, ("seconds", s.into())],
                ),
                _ => say.text(key!("cli-everyone-rate"), &[limit]),
            }
        }
    };
    say.text(
        key!("cli-error"),
        &[
            ("code", e.code.as_str().into()),
            ("message", message.into()),
        ],
    )
}

pub(crate) fn run(say: &Say, opts: &Opts) -> ExitCode {
    let Some(draft) = opts.broadcast.as_ref() else {
        return ExitCode::from(2);
    };
    let text = draft.text.as_deref();
    let stdin = std::io::stdin();
    let body = if text.is_none() && stdin.is_terminal() {
        None
    } else {
        input::body(text, stdin.lock())
    };
    let Some(body) = body else {
        say.err(key!("cli-everyone-body"), &[]);
        return ExitCode::from(2);
    };
    let mut session = match crate::teamcmd::connect_for(say, opts, key!("cli-hub-not-here")) {
        Ok(s) => s,
        Err(code) => return code,
    };
    match send(say, &mut session, draft, body) {
        Ok(line) => {
            crate::out_line(&line);
            ExitCode::SUCCESS
        }
        Err(line) => {
            crate::err_line(&line);
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn counts_distinguish_agents_from_waiting_machines() {
        let say = Say(agora_i18n::Catalog::english());
        let counts = |a: i64, m: i64| {
            say.text(
                key!("cli-everyone-counts"),
                &[("agents", a.into()), ("machines", m.into())],
            )
        };
        assert_eq!(
            counts(1, 1),
            "Sent to one agent. Waiting for one machine to reconnect."
        );
        assert_eq!(
            counts(0, 2),
            "Sent to 0 agents. Waiting for 2 machines to reconnect."
        );
    }

    /// t-10721: a refused message to everyone says which limit, and when the person can send again.
    #[test]
    fn a_refused_message_to_everyone_says_which_limit_and_when_to_try_again() {
        let say = Say(agora_i18n::Catalog::english());
        let refusal = |params: &[(&str, i64)]| v1::ErrorInfo {
            code: "rate.limited".into(),
            params: params
                .iter()
                .map(|(k, v)| {
                    (
                        k.to_string(),
                        v1::ParamValue {
                            value: Some(v1::param_value::Value::Int(*v)),
                        },
                    )
                })
                .collect(),
        };
        let text = |params: &[(&str, i64)]| refused_text(&say, &refusal(params));
        let seconds = text(&[("limit", 6), ("retry_after_s", 50)]);
        assert!(
            seconds.contains("once a minute and 6 times an hour") && seconds.contains("50 seconds"),
            "{seconds}"
        );
        let minutes = text(&[("limit", 6), ("retry_after_s", 3240)]);
        assert!(minutes.contains("54 minutes"), "{minutes}");
        assert!(
            text(&[("limit", 6), ("retry_after_s", 61)]).contains("2 minutes"),
            "rounded up"
        );
        let older = text(&[("limit", 6)]);
        assert!(
            older.contains("once a minute") && !older.contains("seconds"),
            "{older}"
        );
        let queue = text(&[("limit", 32)]);
        assert!(
            queue.contains("32 messages") && queue.contains("offline"),
            "{queue}"
        );
        for t in [&seconds, &minutes, &older] {
            assert!(t.starts_with("Error rate.limited: "), "{t}");
            assert!(
                !t.contains("changes in a minute"),
                "never the generic text: {t}"
            );
        }
        // Any other refusal keeps the shared text.
        let other = v1::ErrorInfo {
            code: "auth.forbidden".into(),
            ..Default::default()
        };
        assert_eq!(refused_text(&say, &other), say.remote_error_text(&other));
    }

    #[test]
    fn only_this_command_interprets_keep_as_a_duration() {
        let args = [
            "hub",
            "broadcast",
            "--machine",
            "n1",
            "--machine",
            "n2",
            "--kind",
            "k",
            "--project",
            "p",
            "--keep",
            "5m",
            "--wake",
            "hello",
        ]
        .map(str::to_owned);
        let (words, o) = crate::split(&args).unwrap();
        assert!(crate::route(&words, &o).is_some());
        let d = o.broadcast.unwrap();
        let p = post(&d, "hello".into(), 123);
        assert!(p.wake);
        assert_eq!(p.deadline_ms, 300123);
        let s = p.scope.unwrap();
        assert_eq!(s.node_ids, ["n1", "n2"]);
        assert_eq!(s.project_ids, ["p"]);
        assert_eq!(s.kinds, ["k"]);
        let default = post(&Draft::default(), "hello".into(), 123);
        assert_eq!(default.deadline_ms, 0);
        assert!(!default.wake);
        assert_eq!(default.scope, Some(v1::BroadcastScope::default()));
        assert!(crate::parse(&["--keep".into(), "5m".into()]).is_none());
        assert!(crate::parse(&["--keep".into(), "5".into()]).is_some());
    }
}
