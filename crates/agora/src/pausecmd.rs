//! ADR-0210 section 10: `agora agent pause` tells this machine's agents, or those of one project, to wrap up before a restart, follows
//! them until they are stopped, and asks when some are not ready in time. `agora agent resume --paused` brings them back. Over the local
//! owner-only socket, so nothing is signed.

use std::collections::BTreeMap;
use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;
use std::time::Duration;

use agora_i18n::key;
use agora_node::control::Client;
use agora_protocol::v1::{
    self, command_ok::Result as Ok_, command_request::Command as Cmd,
    AgentsPauseAfterRestart as After, AgentsPauseChangeKind as Kind, AgentsPausePhase as Phase,
    AgentsPauseRowState as Row,
};

use crate::{call, connect, Opts, Say};

const MINUTE_MS: u64 = 60_000;
/// What is proposed, and what one "wait longer" adds.
const MINUTES: u64 = 5;
/// The node takes at most two hours.
const MINUTES_MAX: u64 = 120;
const LOOK: Duration = Duration::from_secs(1);

fn usage(say: &Say) -> ExitCode {
    say.usage_error();
    ExitCode::from(2)
}

/// What to do after the machine's restart; nothing said: its setting.
fn after(o: &Opts) -> Option<After> {
    match o.after_restart.as_deref() {
        None => Some(After::Unspecified),
        Some("go-on") => Some(After::GoOn),
        Some("wait") => Some(After::Wait),
        Some(_) => None,
    }
}

/// One line typed in the terminal, in small letters. `None`: no terminal, or its input is over.
fn typed(say: &Say, question: &str) -> Option<String> {
    if !std::io::stdin().is_terminal() {
        return None;
    }
    print!("{} ", say.text(question, &[]));
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(n) if n > 0 => Some(line.trim().to_lowercase()),
        _ => None,
    }
}

fn yes(answer: &str) -> bool {
    matches!(answer, "y" | "yes" | "e" | "evet")
}

fn state(say: &Say, c: &mut Client, cmd: Cmd) -> Result<v1::AgentsPauseChanged, ExitCode> {
    match call(say, c, cmd)?.result {
        Some(Ok_::AgentsPause(p)) => Ok(p),
        _ => Err(ExitCode::from(1)),
    }
}

fn change(say: &Say, c: &mut Client, id: &str, kind: Kind) -> Result<(), ExitCode> {
    let wait_ms = match kind {
        Kind::WaitLonger => MINUTES * MINUTE_MS,
        _ => 0,
    };
    let cmd = Cmd::AgentsPauseChange(v1::AgentsPauseChange {
        pause_id: id.into(),
        change: kind as i32,
        wait_ms,
    });
    state(say, c, cmd).map(drop)
}

/// Who would pause and what is lost by it.
fn show(say: &Say, look: &v1::AgentsPausePreviewResult) {
    say.out(
        key!("cli-pause-covers"),
        &[("count", (look.rows.len() as i64).into())],
    );
    for row in &look.rows {
        let id = || ("agent_id", row.agent_id.clone().into());
        let what = if row.terminal {
            key!("cli-pause-row-terminal")
        } else if row.can_continue {
            key!("cli-pause-row")
        } else {
            key!("cli-pause-row-again")
        };
        say.out(what, &[id()]);
        if row.jobs > 0 {
            let count = ("count", i64::from(row.jobs).into());
            say.out(key!("cli-pause-row-jobs"), &[id(), count]);
        }
        if row.prompts_waiting > 0 {
            let count = ("count", i64::from(row.prompts_waiting).into());
            say.out(key!("cli-pause-row-prompts"), &[id(), count]);
        }
        if !row.helpers_elsewhere.is_empty() {
            let helpers = ("helpers", row.helpers_elsewhere.join(", ").into());
            say.out(key!("cli-pause-row-helpers"), &[id(), helpers]);
        }
    }
    if !look.starts_by_itself {
        say.out(key!("cli-pause-no-start"), &[]);
    }
}

fn row_key(state: Row) -> &'static str {
    match state {
        Row::Ready => key!("cli-pause-ready"),
        Row::NeedsYou => key!("cli-pause-needs-you"),
        Row::Paused => key!("cli-pause-paused"),
        Row::NotStopped => key!("cli-pause-not-stopped"),
        Row::Resumed => key!("cli-pause-resumed"),
        // Also a word of a newer node.
        Row::WrappingUp | Row::Unspecified => key!("cli-pause-wrapping-up"),
    }
}

/// `agora agent pause`.
pub(crate) fn pause(say: &Say, o: &Opts) -> ExitCode {
    run(say, o).unwrap_or_else(|code| code)
}

fn run(say: &Say, o: &Opts) -> Result<ExitCode, ExitCode> {
    if !o.positional.is_empty() {
        return Err(usage(say));
    }
    if let Some(id) = &o.cancel {
        if o.all || o.project.is_some() {
            return Err(usage(say));
        }
        change(say, &mut connect(say, o)?, id, Kind::Cancel)?;
        say.out(key!("cli-pause-cancelled"), &[]);
        return Ok(ExitCode::SUCCESS);
    }
    let minutes = o.minutes.unwrap_or(MINUTES);
    if !(1..=MINUTES_MAX).contains(&minutes) {
        say.err(
            key!("cli-pause-bad-minutes"),
            &[("max", (MINUTES_MAX as i64).into())],
        );
        return Err(usage(say));
    }
    let Some(after) = after(o) else {
        say.err(key!("cli-pause-bad-after-restart"), &[]);
        return Err(usage(say));
    };
    let project = match (o.all, o.project.as_deref()) {
        (true, None) => "",
        (false, Some(p)) if !p.is_empty() => p,
        _ => return Err(usage(say)),
    };
    let mut c = connect(say, o)?;
    let cmd = Cmd::AgentsPausePreview(v1::AgentsPausePreview {
        project_id: project.into(),
    });
    let Some(Ok_::AgentsPausePreview(look)) = call(say, &mut c, cmd)?.result else {
        return Err(ExitCode::from(1));
    };
    if look.rows.is_empty() {
        // A mistyped project looks the same, so a script does not go on to its restart.
        if !o.all {
            say.err(
                key!("cli-pause-none-project"),
                &[("project", project.into())],
            );
            return Err(ExitCode::from(1));
        }
        say.out(key!("cli-pause-none"), &[]);
        return Ok(ExitCode::SUCCESS);
    }
    show(say, &look);
    if after == After::GoOn && !look.go_on_refused.is_empty() {
        say.err(key!("cli-pause-go-on-refused"), &[]);
        return Err(ExitCode::from(1));
    }
    if !o.yes {
        match typed(say, key!("cli-pause-ask")) {
            Some(a) if yes(&a) => {}
            Some(_) => {
                say.out(key!("cli-pause-not-started"), &[]);
                return Err(ExitCode::from(1));
            }
            None => {
                say.err(key!("cli-pause-needs-yes"), &[]);
                return Err(ExitCode::from(2));
            }
        }
    }
    let mut random = [0u8; 16];
    if getrandom::getrandom(&mut random).is_err() {
        return Err(ExitCode::from(1));
    }
    let id = format!("{:032x}", u128::from_be_bytes(random));
    let ask = v1::AgentsPause {
        pause_id: id.clone(),
        project_id: project.into(),
        message: say.text(key!("cli-pause-message"), &[]),
        off_message: say.text(key!("cli-pause-off-message"), &[]),
        wait_ms: minutes * MINUTE_MS,
        after_restart: after as i32,
        save_setting: false,
        authorization: None,
    };
    state(say, &mut c, Cmd::AgentsPause(ask.clone()))?;
    say.out(
        key!("cli-pause-started"),
        &[
            ("minutes", (minutes as i64).into()),
            ("pause_id", id.into()),
        ],
    );
    follow(say, &mut c, &ask)
}

/// Says each change until the pause is over. The same request again is answered with the pause as it is, also with how it ended; always
/// on this one connection, since a node that started again does not know the pause and would begin a new one.
fn follow(say: &Say, c: &mut Client, ask: &v1::AgentsPause) -> Result<ExitCode, ExitCode> {
    let mut said: BTreeMap<String, Row> = BTreeMap::new();
    let mut unanswered = false;
    loop {
        let now = state(say, c, Cmd::AgentsPause(ask.clone()))?;
        for row in &now.rows {
            if said.insert(row.agent_id.clone(), row.state()) != Some(row.state()) {
                say.out(
                    row_key(row.state()),
                    &[("agent_id", row.agent_id.clone().into())],
                );
            }
        }
        match now.phase() {
            Phase::Paused | Phase::Done => {
                let all = now.rows.iter().all(|r| r.state() == Row::Paused);
                return Ok(if !all {
                    say.err(key!("cli-pause-some-run"), &[]);
                    ExitCode::from(1)
                } else if ask.project_id.is_empty() {
                    say.out(key!("cli-pause-restart-now"), &[]);
                    ExitCode::SUCCESS
                } else {
                    say.out(key!("cli-pause-project-paused"), &[]);
                    ExitCode::SUCCESS
                });
            }
            Phase::Cancelled => {
                say.err(key!("cli-pause-cancelled"), &[]);
                return Err(ExitCode::from(1));
            }
            Phase::Unanswered => {
                say.err(key!("cli-pause-unanswered"), &[]);
                return Err(ExitCode::from(1));
            }
            Phase::Asking if !unanswered => {
                say.out(key!("cli-pause-late"), &[]);
                let kind = match typed(say, key!("cli-pause-late-ask")).as_deref() {
                    Some("w" | "b") => Kind::WaitLonger,
                    Some("s" | "d") => Kind::StopNow,
                    Some("c" | "i") => Kind::Cancel,
                    // Anything else is asked again.
                    Some(_) => continue,
                    // Nobody to ask here: the pause goes on waiting for an answer from a window.
                    None => {
                        say.err(
                            key!("cli-pause-late-elsewhere"),
                            &[("pause_id", ask.pause_id.clone().into())],
                        );
                        unanswered = true;
                        continue;
                    }
                };
                // Refused when it ended or was answered elsewhere in the meantime: the next look says so.
                let _ = change(say, c, &ask.pause_id, kind);
                continue;
            }
            // Also a phase of a newer node.
            _ => {}
        }
        std::thread::sleep(LOOK);
    }
}

/// `agora agent resume --paused`: all of them. They come back in groups after the answer.
pub(crate) fn resume(say: &Say, o: &Opts) -> ExitCode {
    if !o.positional.is_empty() || o.again {
        return usage(say);
    }
    let mut c = match connect(say, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    match state(say, &mut c, Cmd::AgentsResume(v1::AgentsResume::default())) {
        Ok(p) => {
            let waits = |r: &&v1::AgentsPauseRow| r.state() == Row::Paused;
            let count = p.rows.iter().filter(waits).count() as i64;
            say.out(key!("cli-pause-coming-back"), &[("count", count.into())]);
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}
