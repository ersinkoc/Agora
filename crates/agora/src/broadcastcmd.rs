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
        Err(e) if e.code != "client.unreachable" => Err(say.remote_error_text(&e)),
        _ => Err(failed()),
    }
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
