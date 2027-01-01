//! `agora tui`: the terminal console (ADR-0043). Slice 1 shows machines, agents and what waits for the user; slice 2 answers the
//! first waiting approval from the keyboard (`y` allow, `n` deny) with this terminal's own key (ADR-0028); slice 3 opens an agent's
//! terminal through the hub (`Tab` picks the agent, `Enter` opens it, Ctrl-] comes back).

use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use agora_i18n::{key, Arg};
use agora_protocol::v1::{
    command_request::Command as WireCommand, param_value::Value, ChatEntry, ErrorInfo, Snapshot,
};
use agora_tui::app::{
    Action, App, Area, Ctx, Event as AppEvent, Key, Row, Screen as AppScreen, ALLOW_ALWAYS,
    LAST_REPLY, OPEN_OFFERED, READ_FILES, START_HELPER,
};
use agora_tui::client::{
    password_required, sign_in_with, Answer, ChatEvent, ClientError, Hub, Session, SignInError,
    TermEvent, Update,
};
use agora_tui::device::Device;
use agora_tui::input::Parser;
use agora_tui::pane::ColorMode;
use agora_tui::preview::{Preview, Pumped};
use agora_tui::render::{chat_command, plain, render_chat_view, render_with_signs, ChatCommand};
use agora_tui::split::app_rows_with_signs;
use agora_tui::split::{
    frame_with_signs, reader_frame, start_card_fit, start_card_lines_for, tree_order, View,
};

use crate::hubcli::{hub_dir, new_login_code, own_hub_addr, DEFAULT_LISTEN};
use crate::{home, Opts, Say};

mod approvals;
mod ask;
mod blind;
mod board_actions;
mod commands;
mod console;
mod console_loop;
mod draw;
mod everyone;
mod keys;
mod plain;
mod start;
mod stood;

use approvals::*;
use ask::*;
use blind::*;
use commands::*;
use console::*;
use console_loop::*;
use draw::*;
use keys::*;
use plain::*;
use start::*;
use stood::*;

/// Fewest milliseconds between two refreshes (each one is a fresh snapshot).
const REFRESH_MS: u64 = 500;

fn launch_error(say: &Say, code: String) -> String {
    if agora_tui::outcome_uncertain(&code) {
        return say.text(key!("tui-start-uncertain"), &[]);
    }
    say.text(key!("tui-start-failed"), &[("code", Arg::Str(code))])
}

// The grants list handles this key locally.
const GRANTS_REFRESH: u8 = b'r';

fn revoke_error(say: &Say, e: &ErrorInfo) -> String {
    if agora_tui::not_relayed(e) {
        return say.text(key!("tui-not-relayed"), &[]);
    }
    if agora_tui::outcome_uncertain(&e.code) {
        return say.text(
            key!("tui-revoke-uncertain"),
            &[("refresh", Arg::Str(char::from(GRANTS_REFRESH).to_string()))],
        );
    }
    agora_tui::board::code_text(e, &|id, args| say.text(id, args))
}

fn stop_error(say: &Say, code: String) -> String {
    if agora_tui::outcome_uncertain(&code) {
        return say.text(key!("tui-stop-uncertain"), &[]);
    }
    say.text(key!("tui-stop-failed"), &[("code", Arg::Str(code))])
}

fn answer_error(say: &Say, code: String) -> String {
    if agora_tui::outcome_uncertain(&code) {
        return say.text(key!("tui-answer-uncertain"), &[]);
    }
    say.text(key!("tui-answer-failed"), &[("code", Arg::Str(code))])
}

/// Keep the hub's reason when it explicitly refuses to forget an agent.
fn forget_notice(say: &Say, result: Result<(), ErrorInfo>) -> String {
    let Err(error) = result else {
        return say.text(key!("tui-forgot"), &[]);
    };
    let reason = match error.code.as_str() {
        code if !agora_tui::not_relayed(&error) && agora_tui::outcome_uncertain(code) => {
            return say.text(key!("tui-forget-uncertain"), &[])
        }
        "node.offline" => return say.text(key!("tui-not-relayed"), &[]),
        _ => {
            let args: Vec<_> = error
                .params
                .iter()
                .filter_map(|(k, v)| match &v.value {
                    Some(_) if error.code == "auth.forbidden" && k == "action" => Some((
                        k.as_str(),
                        Arg::Str(say.text(key!("tui-forget-action"), &[])),
                    )),
                    Some(Value::Str(s)) => Some((k.as_str(), Arg::Str(s.clone()))),
                    Some(Value::Int(i)) => Some((k.as_str(), Arg::Num(*i))),
                    None => None,
                })
                .collect();
            say.0
                .render(&error.code.replace('.', "-"), &args)
                .unwrap_or(error.code)
        }
    };
    // A sentence that ends in an empty or padded parameter must not leave a space before the closing text.
    let reason = reason.trim().to_string();
    // Error parameters come from the hub; they must not become terminal control sequences.
    plain(&say.text(key!("tui-forget-failed"), &[("reason", Arg::Str(reason))])).replace('\n', " ")
}

/// The first press of `u` or `U`: which key, for which agent, when.
type Armed = (u8, String, Instant);

/// How long the second press of `u` / `U` may come after the first.
const CONFIRM_WITHIN: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq)]
enum ResumeKey {
    NotInterrupted,
    /// `u` on an agent that cannot continue its own conversation: it never quietly starts a new one.
    CannotResume,
    /// Its process from before the restart still runs: `x` stops it first.
    StillRunning,
    /// First press: the same key again within [`CONFIRM_WITHIN`] does it.
    Confirm {
        fresh: bool,
    },
    Go {
        fresh: bool,
    },
}

/// ADR-0060: what `u` (Resume) or `U` (Start again) does now for the selected agent. Each needs the same key twice within five seconds;
/// another key, another agent or a later press starts over.
fn resume_key(
    snapshot: &Snapshot,
    selected: &str,
    key: u8,
    armed: &mut Option<Armed>,
    now: Instant,
) -> ResumeKey {
    let fresh = key == b'U';
    let Some(a) = snapshot
        .agents
        .iter()
        .find(|a| a.agent_id == selected && agora_tui::render::waits_for_resume(a))
    else {
        *armed = None;
        return ResumeKey::NotInterrupted;
    };
    if a.still_running {
        *armed = None;
        return ResumeKey::StillRunning;
    }
    if !fresh && !a.resumable {
        *armed = None;
        return ResumeKey::CannotResume;
    }
    let again = armed.take().is_some_and(|(k, id, at)| {
        k == key && id == selected && now.duration_since(at) <= CONFIRM_WITHIN
    });
    if again {
        ResumeKey::Go { fresh }
    } else {
        *armed = Some((key, selected.to_string(), now));
        ResumeKey::Confirm { fresh }
    }
}

/// ADR-0060: Resume (or, with `fresh`, Start again) the selected agent, which its machine reported interrupted or a pause stopped (ADR-0210). Signed by this
/// terminal's key for exactly that agent and choice.
fn resume(
    say: &Say,
    session: &mut Session,
    snapshot: &Snapshot,
    selected: &str,
    fresh: bool,
) -> String {
    let Some(a) = snapshot
        .agents
        .iter()
        .find(|a| a.agent_id == selected && agora_tui::render::waits_for_resume(a))
    else {
        return say.text(key!("tui-resume-not-interrupted"), &[]);
    };
    if !fresh && !a.resumable {
        return say.text(key!("tui-resume-cannot"), &[]);
    }
    let (node, local) = selected.split_once('/').unwrap_or(("", selected));
    let fail = |code: &str| {
        say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str(code.into()))],
        )
    };
    let Some(device) = device() else {
        return fail("device");
    };
    let Some(auth) = device.authorize(node, "resume", local, "", "", fresh, false, now_ms()) else {
        return fail("client.sign");
    };
    let asked = agora_protocol::v1::AgentResume {
        agent_id: local.to_string(),
        new_session: fresh,
        authorization: Some(auth),
    };
    match session.resume_in(node, asked) {
        // Named as the tree names it (the agent keeps its id when it comes back).
        Ok(agent) => {
            let name = snapshot
                .agents
                .iter()
                .find(|a| a.agent_id == agent || a.agent_id == selected)
                .map_or(agent.clone(), |a| {
                    agora_tui::split::agent_name(&a.agent_id, &a.kind)
                });
            say.text(key!("tui-resumed"), &[("agent", Arg::Str(name))])
        }
        Err(e) if e.code == "approval.signature_invalid" => {
            not_trusted(say, &device, node_binary(snapshot, node).as_deref())
        }
        Err(e) => resume_notice(say, &e),
    }
}

/// ADR-0049: the hub refused `command` because of the person's role or projects (a viewer, or a member outside their projects), naming
/// the refused command's schema name (`AgentStart`) in `action`. A machine that limits this device to other projects names its own
/// action (`directory`, `grant.create`), so that refusal is not the person's role (#1044).
fn refused_for_role(error: &ErrorInfo, command: &str) -> bool {
    error.code == "auth.forbidden"
        && matches!(
            error.params.get("action").and_then(|v| v.value.as_ref()),
            Some(Value::Str(s)) if s == command
        )
}

/// Why a start (`command`: `AgentStart`, or `DirectoryInspect` for a folder) did not happen: the person's role in words when the hub
/// refused it for that, else the code.
fn start_refusal(say: &Say, error: &ErrorInfo, command: &str) -> String {
    if refused_for_role(error, command) {
        return say.text(key!("tui-start-role"), &[]);
    }
    // t-2937: a folder signature outside the machine's time window says the clocks, not "Approval directory has expired".
    if error.code == "approval.expired" {
        return say.text(key!("tui-clock-off"), &[]);
    }
    say.text(
        key!("tui-start-failed"),
        &[("code", Arg::Str(error.code.clone()))],
    )
}

/// Why a resume did not happen, in the selected language (the node's code and parameters, rendered from `errors.ftl`; the person's role
/// in words when the hub refused it for that, #1044).
fn resume_notice(say: &Say, error: &ErrorInfo) -> String {
    if agora_tui::not_relayed(error) {
        return say.text(key!("tui-not-relayed"), &[]);
    }
    if agora_tui::outcome_uncertain(&error.code) {
        return say.text(key!("tui-resume-uncertain"), &[]);
    }
    if refused_for_role(error, "AgentResume") {
        return say.text(key!("tui-resume-role"), &[]);
    }
    if error.code == "approval.expired" {
        return say.text(key!("tui-clock-off"), &[]);
    }
    let args: Vec<_> = error
        .params
        .iter()
        .filter_map(|(k, v)| match &v.value {
            Some(Value::Str(s)) => Some((k.as_str(), Arg::Str(s.clone()))),
            Some(Value::Int(i)) => Some((k.as_str(), Arg::Num(*i))),
            None => None,
        })
        .collect();
    let reason = say
        .0
        .render(&error.code.replace('.', "-"), &args)
        .unwrap_or_else(|| error.code.clone())
        .trim()
        .to_string();
    // Parameters come from the node; they must not become terminal control sequences.
    plain(&say.text(key!("tui-resume-failed"), &[("reason", Arg::Str(reason))])).replace('\n', " ")
}

/// This terminal's key, made the first time it is needed and kept in a file only its owner can read.
fn device() -> Option<Device> {
    let path = home().join("tui-device.p8");
    if let Some(d) = std::fs::read(&path)
        .ok()
        .and_then(|b| Device::from_pkcs8(&b))
    {
        return Some(d);
    }
    let (d, bytes) = Device::generate()?;
    std::fs::create_dir_all(home()).ok()?;
    agora_platform::write_private(&path, &bytes).ok()?;
    Some(d)
}

/// The name this terminal registers under (ADR-0061): what the person sees beside its fingerprint on their other devices.
fn device_name(say: &Say) -> String {
    // zsh (the macOS login shell) does not export `HOSTNAME`, so the machine's own name is the fallback: a device named
    // "Terminal on " cannot be told apart in a trust listing.
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .filter(|h| !h.trim().is_empty())
        .or_else(agora_platform::hostname)
        .unwrap_or_default();
    let name = say.text(key!("tui-device-name"), &[("host", Arg::Str(host))]);
    name.chars().filter(|c| !c.is_control()).take(64).collect()
}

/// The places that ask for a grant (#810): each one's command set comes from here, so a test can say what every place signs.
#[derive(Clone, Copy, Debug)]
enum Site {
    /// The split view's attached terminal.
    AttachTyping,
    /// The grant key (Ctrl-] then g) in the console.
    GrantKey,
    /// A message from the split view's chat.
    SplitPrompt,
    /// A message from the console's chat tab.
    ChatPrompt,
    /// Stopping from the split view.
    SplitStop,
    /// Stopping from the console.
    ConsoleStop,
    /// "Give to an agent" from the board.
    BoardGive,
}

impl Site {
    fn commands(self) -> &'static [&'static str] {
        match self {
            Site::AttachTyping | Site::GrantKey => &TYPING_INPUT,
            Site::SplitPrompt | Site::ChatPrompt => &PROMPT,
            Site::SplitStop | Site::ConsoleStop => &STOP,
            Site::BoardGive => &GIVE,
        }
    }
}

/// Ctrl-] : the key that leaves an opened terminal (the same one `agora terminal attach` uses).
const DETACH: u8 = 0x1d;

pub fn tui(say: &Say, o: &Opts) -> ExitCode {
    let dir = hub_dir(o);
    // On the hub's own machine the directory has everything: its CA and a way to make a code. Elsewhere the user passes them.
    let ca_pem = match &o.ca {
        Some(path) => std::fs::read_to_string(path).ok(),
        None => std::fs::read_to_string(dir.join("ca.pem")).ok(),
    };
    let Some(ca_pem) = ca_pem else {
        say.err(key!("tui-need-hub"), &[]);
        return ExitCode::from(2);
    };
    // Without `--hub`: where the hub in that folder says it listens (it may run on a port of its own), else the default.
    let addr = o
        .hub
        .clone()
        .or_else(|| own_hub_addr(&dir))
        .unwrap_or_else(|| DEFAULT_LISTEN.to_string());
    // On the hub's machine (no `--hub`, or `--hub-dir` given with it: the front door's hub on a port of its own, ADR-0062) a sign-in
    // code is made from the hub's folder whenever one is needed; nobody types one.
    let local = o.hub.is_none() || o.hub_dir.is_some();
    let hub = Hub {
        addr: addr.clone(),
        ca_pem,
    };
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    // F518975: the sentences that name a key take it from the keys in force: the person's in the console, below; the plain list's are
    // the defaults.
    let words = say;
    let keyed = |keys: &agora_tui::keys::Keymap| Say(agora_tui::keys::words::fill(&words.0, keys));
    let say = &keyed(&agora_tui::keys::Keymap::default());
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let hub_arg = [("hub", Arg::Str(addr))];
    // t-6158: a code sign-in from another machine gives the hub's screen password when the hub asks for one (ADR-0067), read here with
    // echo off before the console takes the terminal. Without a terminal nothing is sent, so no try is spent. The password is kept only
    // until the one sign-in that uses it reaches the hub.
    let mut password: Option<String> = None;
    if !local && o.code.is_some() && matches!(password_required(&hub), Ok(true)) {
        if !std::io::stdin().is_terminal() {
            say.err(key!("tui-password-needs-terminal"), &[]);
            return ExitCode::from(2);
        }
        match agora_platform::read_secret_line_with_prompt(
            &say.text(key!("tui-password-prompt"), &hub_arg),
        ) {
            Ok(p) => password = Some(p),
            // Ctrl-C: the terminal is already back to normal; stop as an interrupted program does.
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return ExitCode::from(130),
            Err(_) => {
                say.err(key!("tui-password-needs-terminal"), &[]);
                return ExitCode::from(2);
            }
        }
    }
    let password_sent = password.is_some();
    // Why the last code sign-in was refused, for the words said when it ends the client.
    let mut refused: Option<SignInError> = None;

    // Keys come from the terminal in raw mode (only when there is one); a thread hands them over so the loop never blocks on them.
    let raw = std::io::stdin()
        .is_terminal()
        .then(agora_platform::RawMode::enable)
        .and_then(Result::ok);
    let keys = raw.is_some();
    if let Some(raw) = raw.as_ref() {
        // A stop signal (SIGTERM, SIGHUP, SIGINT) puts the terminal back and then ends the process as it always did, wherever the
        // program is waiting: no loop of this console has to look for it.
        let _ = agora_platform::restore_terminal_on_stop(raw, agora_tui::backend::RESET);
    }
    // The console takes the whole window while it runs (the alternate screen) and gives the old one back when it ends.
    struct FullScreen(bool);
    impl Drop for FullScreen {
        fn drop(&mut self) {
            if self.0 {
                let mut out = std::io::stdout();
                let _ = write!(out, "\x1b[?25h\x1b[?1049l");
                let _ = out.flush();
            }
        }
    }
    // ADR-0063: with a keyboard the console is the app shell, drawn with ratatui on the alternate screen (left again when it is
    // dropped); without one (output piped) the plain list, as before.
    let mut console_state = if keys {
        match agora_tui::backend::Screen::enter() {
            Ok(window) => Some(Console::new(
                window,
                if color {
                    ColorMode::from_env(
                        None,
                        std::env::var("COLORTERM").ok().as_deref(),
                        std::env::var("TERM").ok().as_deref(),
                        std::env::var("WT_SESSION")
                            .or_else(|_| std::env::var("TERM_PROGRAM"))
                            .ok()
                            .as_deref(),
                    )
                } else {
                    ColorMode::Mono
                },
            )),
            Err(_) => None,
        }
    } else {
        None
    };
    // ADR-0068 decision 6: the person's keys (`keybindings.json` in the Agora folder, the web window's format); the defaults when there
    // is none, and when it cannot be used (the notice says why).
    let keys_notice = console_state
        .as_mut()
        .and_then(|c| use_keys(say, &mut c.app, &keys_file()));
    let own_words = console_state.as_ref().map(|c| keyed(&c.app.keys));
    let say = own_words.as_ref().unwrap_or(say);
    // ADR-0113: the theme kept from the last run (none: the terminal's own colours).
    if let Some(c) = console_state.as_mut() {
        let choice = agora_tui::theme::folder::load_choice(
            &home().join(agora_tui::theme::folder::CHOICE_FILE),
        );
        if let Some(n) = apply_theme(say, c, choice) {
            c.notice = n;
        }
        // ADR-0068: the arrangement of the last run (the tabs, or a tiled layout), when it can be read.
        let file = current_layout_file();
        if let Some(ws) = agora_tui::layout::store::load_workspace(&file) {
            c.app.set_workspace(ws);
        }
        c.layout_saved = layout_text(&c.app);
        c.layout_file = Some(file);
        // M6.7: the alert settings (`tui-settings` in the Agora folder; the bell on, desktop notifications off when there is none), and
        // whether the output is a terminal at all (no bell or OSC sequence ever goes into a pipe or a file).
        let settings = home().join(agora_tui::alerts::FILE);
        c.alerts = agora_tui::alerts::Alerts::new(agora_tui::alerts::load(&settings));
        c.app.bell = c.alerts.prefs.sound;
        c.settings_file = Some(settings);
        c.alerts_tty = std::io::stdout().is_terminal();
        if let Some(n) = keys_notice {
            c.notice = if c.notice.is_empty() {
                n
            } else {
                format!("{}\n{n}", c.notice)
            };
        }
    }
    // Said once the hub has answered: "Connecting" is written over it first (t-13879).
    let mut own_files = console_state
        .as_ref()
        .map(|c| c.notice.clone())
        .unwrap_or_default();
    let _full = FullScreen(keys && console_state.is_none());
    if keys && console_state.is_none() {
        let _ = write!(std::io::stdout(), "\x1b[?1049h");
    }
    let (tx, rx) = mpsc::channel::<u8>();
    if keys {
        std::thread::spawn(move || {
            let mut b = [0u8; 1];
            while std::io::stdin().read(&mut b).is_ok_and(|n| n == 1) {
                if tx.send(b[0]).is_err() {
                    break;
                }
            }
            // The terminal is gone (closed window, lost SSH session): the client ends instead of running on unseen.
            STDIN_GONE.store(true, std::sync::atomic::Ordering::Release);
        });
    }
    let eol = if keys { "\r\n" } else { "\n" };

    let mut token: Option<String> = None;
    let mut first = true;
    let mut code_used = false;
    let mut snapshot: Option<Snapshot> = None;
    // t-6444: the certificate ends this list already asked a fresh snapshot about (`agora_tui::cert_lapse`), across reconnects.
    let mut lapse_asked = agora_tui::cert_lapse::LapseAsked::default();
    let mut notice = String::new();
    let mut selected = String::new();
    let mut cost = 0u64;
    // ADR-0060: the first press of u / U, waiting for the same key again (see `resume_key`).
    let mut armed: Option<Armed> = None;
    let mut was_connected = false;
    // F518222: the plain list's, as the console has its own ([`Console::blind`]).
    let mut blind = Blind::default();
    let mut typing_lost = false;
    loop {
        // No terminal left to show anything in: stop trying to connect.
        if terminal_gone() {
            return ExitCode::SUCCESS;
        }
        if first {
            match console_state.as_mut() {
                // The console's own screen says it (stderr would write over it).
                Some(c) => show_notice(say, c, say.text(key!("tui-connecting"), &hub_arg)),
                None => say.err(key!("tui-connecting"), &hub_arg),
            }
        }
        let session = (|| {
            let t = match &token {
                Some(t) => t.clone(),
                None => {
                    // A code from the flag until it reaches the hub; on the hub's machine a new one whenever it is needed.
                    let code = match (&o.code, local) {
                        (Some(c), _) if !code_used => c.clone(),
                        (_, true) => new_login_code(&dir).map_err(|_| ClientError::Refused)?,
                        _ => return Err(ClientError::Refused),
                    };
                    let signed = sign_in_with(&hub, &code, password.as_deref());
                    if !matches!(signed, Err(SignInError::Unreachable | SignInError::NoRoute)) {
                        code_used = true;
                        password = None;
                    }
                    signed.map_err(|e| {
                        let client = match e {
                            SignInError::Unreachable => ClientError::Unreachable,
                            SignInError::NoRoute => ClientError::NoRoute,
                            SignInError::Refused => ClientError::Refused,
                            SignInError::TooMany { .. } => ClientError::TooMany,
                        };
                        refused = Some(e);
                        client
                    })?
                }
            };
            let mut s = Session::connect_terminal(&hub, &t)?;
            token = Some(t);
            // ADR-0061: this terminal's key is registered with the hub at every sign-in (a candidate, never trust by itself).
            if let Some(d) = device() {
                let _ = s.register_device(&d, &device_name(say));
            }
            Ok(s)
        })();
        let mut session = match session {
            Ok(s) => s,
            Err(ClientError::Refused | ClientError::TooMany) => {
                // Honour sign-out even on the local machine: do not make a new code behind the person's back.
                let ended = token.take().is_some();
                if ended || first || !local {
                    // On the hub's machine nobody is asked for a code: the client makes its own.
                    let message = if ended {
                        if local {
                            say.text(key!("tui-session-ended-local"), &[])
                        } else {
                            say.text(key!("tui-session-ended"), &[])
                        }
                    } else if local {
                        say.text(key!("tui-signin-failed-local"), &[])
                    } else {
                        signin_refused_text(say, refused.take(), password_sent)
                    };
                    // The message is for the screen the person came from: the console's screen is left first (it would not be seen
                    // on the alternate screen), and a line ends with CR LF while the keyboard is still in raw mode.
                    drop(console_state.take());
                    if keys {
                        let mut out = std::io::stdout();
                        let _ = out.write_all(agora_tui::backend::RESET);
                        let _ = out.flush();
                    }
                    crate::err_text(&format!("{message}{eol}"));
                    return ExitCode::from(1);
                }
                if away(console_state.as_mut(), &mut blind, &rx) {
                    return ExitCode::SUCCESS;
                }
                continue;
            }
            Err(e @ (ClientError::Unreachable | ClientError::NoRoute)) => {
                // F517958: "lost" only for a connection there was.
                let key = match e {
                    ClientError::NoRoute if agora_platform::NETWORK_SEND_NEEDS_PERMISSION => {
                        key!("tui-kept-off")
                    }
                    _ if was_connected => key!("tui-lost"),
                    _ => key!("tui-no-answer"),
                };
                match console_state.as_mut() {
                    Some(c) => show_notice(say, c, say.text(key, &hub_arg)),
                    None => say.err(key, &hub_arg),
                }
                first = false;
                if away(console_state.as_mut(), &mut blind, &rx) {
                    return ExitCode::SUCCESS;
                }
                continue;
            }
        };
        first = false;
        was_connected = true;
        read_between_keys(&session);
        if let Some(c) = console_state.as_mut() {
            connected_again(
                say,
                &hub_arg,
                &mut c.notice,
                &mut c.give_lacking,
                &mut c.pair,
                &mut c.role,
            );
            if c.notice.is_empty() {
                c.notice = std::mem::take(&mut own_files);
            }
            let next = console(say, &mut session, &rx, &hub_arg, color, c);
            c.typing_lost |= session.typing_left_unsure();
            match next {
                Next::Quit => return ExitCode::SUCCESS,
                Next::Reconnect => continue,
                Next::Lost if away(Some(c), &mut blind, &rx) => return ExitCode::SUCCESS,
                Next::Lost => continue,
            }
        }
        session.follow_live();
        let mut dirty_since: Option<Instant> = None;
        // t-13411: something applied to the list is not drawn yet, and whether tokens or cost were among it.
        let mut applied = agora_tui::client::Applied::default();
        // #1086, #1099: the plain list does not ask the hub for the role; it is learnt from a folder the hub refuses for it. ADR-0106: a
        // hub that names the role in its `Welcome` says it at once.
        let person = session.person_role();
        let mut role = match person {
            agora_protocol::v1::PersonRole::Owner => agora_tui::picker::Role::Owner,
            agora_protocol::v1::PersonRole::Member | agora_protocol::v1::PersonRole::Viewer => {
                agora_tui::picker::Role::Limited
            }
            agora_protocol::v1::PersonRole::Unspecified => agora_tui::picker::Role::Unknown,
        };
        let viewer = person == agora_protocol::v1::PersonRole::Viewer;
        // ADR-0057: the `agent.start` requests read whole in the reader, which y may then allow even where the panel cannot show them.
        let mut read_whole: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut last_refresh = Instant::now();
        // With a keyboard: machines and agents on the left, the selected agent's terminal on the right, a status line. Without one
        // (output piped): the plain list, as before.
        let drawn_requests = std::cell::RefCell::new(Drawn::default());
        let paint = |snapshot: &Option<Snapshot>,
                     selected: &str,
                     notice: &str,
                     cost: u64,
                     preview: Option<&Preview>,
                     signs: &agora_tui::client::SessionSigns| {
            if let Some(s) = snapshot {
                let mut out = std::io::stdout().lock();
                if keys {
                    let (cols, rows) = agora_platform::terminal_size().unwrap_or((100, 30));
                    let view = View {
                        snapshot: s,
                        selected,
                        screen: preview.filter(|p| p.agent == selected).map(Preview::screen),
                        notice,
                        color,
                        cols,
                        rows,
                        now_ms: now_ms(),
                        viewer,
                    };
                    let sent = out.write_all(frame_with_signs(&view, &text, signs).as_bytes());
                    let shown = if sent.is_ok() {
                        split_requests(s, selected)
                    } else {
                        Vec::new()
                    };
                    drawn_requests.borrow_mut().show(shown, Instant::now());
                } else {
                    let lines = render_with_signs(
                        s,
                        color,
                        keys,
                        selected,
                        notice,
                        cost,
                        now_ms(),
                        &text,
                        signs,
                    );
                    let _ = write!(out, "\x1b[H\x1b[2J{}{eol}", lines.join(eol));
                }
                let _ = out.flush();
            }
        };
        let mut signs = agora_tui::client::SessionSigns::default();
        let mut preview: Option<Preview> = None;
        let mut last_draw = Instant::now();
        let mut last_applied = last_draw;
        // A change that came too soon after the last frame is drawn on a later turn, never dropped.
        let mut pending = false;
        let mut window = agora_platform::terminal_size();
        let connected = Instant::now();
        let (mut listed, mut live) = (false, false);
        loop {
            // Watching a terminal: wake often enough that its output looks live.
            let wait = if preview.is_some() { 30 } else { 250 };
            match session.next(Duration::from_millis(wait)) {
                Update::Snapshot(s) => {
                    signs = agora_tui::client::SessionSigns::from_reports(&s, session.configs());
                    snapshot = Some(*s);
                    listed = true;
                    cost = session.usage_total().unwrap_or(cost);
                    paint(
                        &snapshot,
                        &selected,
                        &notice,
                        cost,
                        preview.as_ref(),
                        &signs,
                    );
                    dirty_since = None;
                }
                Update::Changed => {
                    dirty_since.get_or_insert_with(Instant::now);
                }
                Update::Quiet => {}
                Update::Closed => {
                    say.err(key!("tui-lost"), &hub_arg);
                    typing_lost |= session.typing_left_unsure();
                    if away(None, &mut blind, &rx) {
                        return ExitCode::SUCCESS;
                    }
                    break;
                }
            }
            // t-13411: what changed on the machines since the snapshot, into it, drawn as seldom as a fresh one would be.
            if let Some(s) = snapshot.as_mut() {
                let did = session.apply_live(s);
                applied.changed |= did.changed;
                applied.usage |= did.usage;
            }
            if applied.changed && last_applied.elapsed() >= Duration::from_millis(REFRESH_MS) {
                if std::mem::take(&mut applied).usage {
                    cost = session.usage_total().unwrap_or(cost);
                }
                last_applied = Instant::now();
                paint(
                    &snapshot,
                    &selected,
                    &notice,
                    cost,
                    preview.as_ref(),
                    &signs,
                );
            }
            // ADR-0161: the agents' activity lines since the snapshot, into it; the plain list shows them under their agents.
            if let Some(s) = snapshot.as_mut() {
                let mut changed = session.take_configs_changed();
                if changed {
                    signs = agora_tui::client::SessionSigns::from_reports(s, session.configs());
                    pending |= keys;
                }
                for line in session.take_activity() {
                    changed |= agora_tui::activity::apply(s, line);
                }
                if changed && !keys {
                    paint(
                        &snapshot,
                        &selected,
                        &notice,
                        cost,
                        preview.as_ref(),
                        &signs,
                    );
                }
            }
            let draw =
                |s: &Option<Snapshot>, id: &str, note: &str, cost: u64, p: Option<&Preview>| {
                    paint(s, id, note, cost, p, &signs)
                };
            let mut link_lost = false;
            if keys {
                let mut redraw = pending || window != agora_platform::terminal_size();
                if let Some(s) = &snapshot {
                    // Something is always selected while there are agents, and the panel shows the selected one.
                    let order = tree_order(s);
                    if !order.contains(&selected) {
                        // First choice: an agent whose terminal can be shown.
                        selected = order
                            .iter()
                            .find(|a| s.terminals.iter().any(|t| &t.agent_id == *a))
                            .or(order.first())
                            .cloned()
                            .unwrap_or_default();
                        redraw = true;
                    }
                    follow(&mut session, s, &selected, &mut preview, &mut None);
                }
                window = agora_platform::terminal_size();
                if let Some(p) = preview.as_mut() {
                    match p.pump(&mut session) {
                        Pumped::Nothing => {}
                        Pumped::Changed => redraw = true,
                        Pumped::Ended => {
                            preview = None;
                            redraw = true;
                        }
                        Pumped::Lost => link_lost = true,
                    }
                }
                // At most 25 frames a second, however fast the agent writes.
                pending = redraw && last_draw.elapsed() < Duration::from_millis(40);
                if redraw && !pending {
                    draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                    last_draw = Instant::now();
                }
                // F518222: a live screen is on: the list, and the selected agent's terminal when it has one to show.
                live = live
                    || connected.elapsed() >= PANE_PATIENCE
                    || listed && !pending && preview.as_ref().is_none_or(Preview::painted);
            }
            // The terminal is gone: end, as the console does.
            if terminal_gone() {
                return ExitCode::SUCCESS;
            }
            if blind.on() {
                if blind.read(&rx, Instant::now(), &mut plain_quit) {
                    return ExitCode::SUCCESS;
                }
                if live {
                    typing_lost |= blind.end().unwrap_or(false);
                }
            }
            if !blind.on() && keys && std::mem::take(&mut typing_lost) {
                notice = say.text(key!("tui-typing-lost"), &[]);
                draw(&snapshot, &selected, &notice, cost, preview.as_ref());
            }
            while !blind.on() {
                let Ok(k) = rx.try_recv() else {
                    break;
                };
                // Arrow keys and Shift-Tab arrive as `ESC [ x`.
                let k = if k == 0x1b {
                    match (
                        rx.recv_timeout(Duration::from_millis(15)),
                        rx.recv_timeout(Duration::from_millis(15)),
                    ) {
                        (Ok(b'['), Ok(b'A')) => b'k',
                        (Ok(b'['), Ok(b'B')) => b'j',
                        (Ok(b'['), Ok(b'Z')) => b'K',
                        _ => continue,
                    }
                } else {
                    k
                };
                match plain_key(viewer, keys, k) {
                    PlainKey::Move => {
                        if let Some(s) = &snapshot {
                            let order = tree_order(s);
                            let at = order.iter().position(|a| *a == selected);
                            let len = order.len().max(1);
                            let next = match (k, at) {
                                (b'\t' | b'j', Some(i)) => (i + 1) % len,
                                (_, Some(i)) => (i + len - 1) % len,
                                (_, None) => 0,
                            };
                            selected = order.get(next).cloned().unwrap_or_default();
                            follow(&mut session, s, &selected, &mut preview, &mut None);
                            draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                            last_draw = Instant::now();
                        }
                    }
                    PlainKey::Quit => return ExitCode::SUCCESS,
                    // ADR-0106: a viewer's list watches; nothing that changes something is sent (the hub would refuse it, written down).
                    PlainKey::Watching => {
                        notice = say.text(key!("tui-viewer-watching"), &[]);
                        draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                    }
                    PlainKey::Answer => {
                        if let Some(s) = &snapshot {
                            // Only the request on the screen, once it stood there: never one that took its place since.
                            if !split_may_answer(
                                s,
                                &selected,
                                &mut drawn_requests.borrow_mut(),
                                Instant::now(),
                            ) {
                                notice = say.text(key!("tui-look-again"), &[]);
                                draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                                continue;
                            }
                            if k == b'y' {
                                if let Some(a) =
                                    agora_tui::client::answered_approval(s, Some(&selected))
                                        .filter(|a| a.action != "agent.start")
                                {
                                    // The split list shows only a summary of ordinary requests.
                                    let mut ask = Plain::new(&rx);
                                    if !review_request(say, s, a, &mut ask) {
                                        draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                                        continue;
                                    }
                                    let lines = request_confirm_lines(say, Answer::Allow);
                                    let area = window_area();
                                    bracketed_paste(true);
                                    let wait = Duration::from_secs(120);
                                    let key = request_key(say, &mut ask, &lines, wait);
                                    bracketed_paste(false);
                                    if window_area() == area {
                                        let reply = request_confirm_answer(key, Answer::Allow);
                                        if let Ok(reply) = box_reply(reply, &lines, Some(area)) {
                                            notice = answer_request(say, &mut session, s, a, reply);
                                            dirty_since.get_or_insert_with(Instant::now);
                                        }
                                    }
                                    draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                                    continue;
                                }
                            }
                            // A start request is allowed only once all of it was in view: in the panel, or in the reader.
                            if k == b'y'
                                && start_unread(
                                    s,
                                    &selected,
                                    color,
                                    &read_whole,
                                    &text,
                                    agora_platform::terminal_size().unwrap_or((100, 30)),
                                )
                                .is_some()
                            {
                                notice = say.text(key!("tui-split-read-first"), &[]);
                                draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                                continue;
                            }
                            if k == b'y'
                                && !confirm_skipping_start(
                                    say,
                                    s,
                                    &selected,
                                    &text,
                                    &mut Plain::new(&rx),
                                )
                            {
                                notice = String::new();
                                draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                                continue;
                            }
                            let reply = if k == b'y' {
                                Answer::Allow
                            } else {
                                Answer::Deny
                            };
                            notice = answer(say, &mut session, s, &selected, reply);
                            dirty_since.get_or_insert_with(Instant::now);
                            draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                        }
                    }
                    PlainKey::Folder => {
                        if let Some(sn) = &snapshot {
                            // The picker reads keys itself; the panel's terminal is let go meanwhile.
                            if let Some(p) = preview.take() {
                                p.close(&mut session);
                            }
                            notice = start_in_folder(
                                say,
                                &mut session,
                                sn,
                                &selected,
                                &mut Plain::new(&rx),
                                color,
                                &mut role,
                            );
                            dirty_since.get_or_insert_with(Instant::now);
                            draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                        }
                    }
                    PlainKey::Ask => {
                        notice = ask_approval(say, &mut session);
                        draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                    }
                    PlainKey::Devices => {
                        if let Some(p) = preview.take() {
                            p.close(&mut session);
                        }
                        notice = approve_device(
                            say,
                            &mut session,
                            snapshot.as_ref(),
                            &mut Plain::new(&rx),
                        );
                        dirty_since.get_or_insert_with(Instant::now);
                        draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                    }
                    PlainKey::Start => {
                        if let Some(sn) = &snapshot {
                            notice = start(say, &mut session, sn, &selected, &mut Plain::new(&rx));
                            dirty_since.get_or_insert_with(Instant::now);
                            draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                        }
                    }
                    // ADR-0060: an agent that stopped with its machine comes back (u) or starts again in its folder (U).
                    PlainKey::Resume => {
                        if let Some(sn) = &snapshot {
                            let agent = [(
                                "agent",
                                Arg::Str(agora_tui::split::decision_label(sn, &selected, true)),
                            )];
                            notice = match resume_key(sn, &selected, k, &mut armed, Instant::now())
                            {
                                ResumeKey::NotInterrupted => {
                                    say.text(key!("tui-resume-not-interrupted"), &[])
                                }
                                ResumeKey::CannotResume => say.text(key!("tui-resume-cannot"), &[]),
                                ResumeKey::StillRunning => {
                                    say.text(key!("tui-resume-still-running"), &[])
                                }
                                ResumeKey::Confirm { fresh: false } => {
                                    say.text(key!("tui-resume-confirm"), &agent)
                                }
                                ResumeKey::Confirm { fresh: true } => {
                                    say.text(key!("tui-again-confirm"), &agent)
                                }
                                ResumeKey::Go { fresh } => {
                                    resume(say, &mut session, sn, &selected, fresh)
                                }
                            };
                            dirty_since.get_or_insert_with(Instant::now);
                            draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                        }
                    }
                    PlainKey::Forget => {
                        // A closed agent leaves every client's list; a running one is stopped first (x).
                        let running = snapshot.as_ref().is_some_and(|s| {
                            s.agents.iter().any(|a| a.agent_id == selected && a.running)
                        });
                        if !selected.is_empty() {
                            notice = if running {
                                say.text(key!("tui-forget-running"), &[])
                            } else {
                                let name = snapshot.as_ref().map_or_else(
                                    || selected.clone(),
                                    |s| agora_tui::split::decision_label(s, &selected, false),
                                );
                                let question = say
                                    .text(key!("tui-forget-confirm"), &[("agent", Arg::Str(name))]);
                                if confirmed(&mut Plain::new(&rx), &question, CONFIRM_WAIT) {
                                    forget_notice(say, session.forget_agent(&selected))
                                } else {
                                    String::new()
                                }
                            };
                            dirty_since.get_or_insert_with(Instant::now);
                            draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                        }
                    }
                    PlainKey::Stop => {
                        if !selected.is_empty() {
                            let (node, local) = selected.split_once('/').unwrap_or(("", &selected));
                            let scope = format!("agent:{local}");
                            let running = snapshot.as_ref().is_some_and(|s| {
                                s.agents.iter().any(|a| a.agent_id == selected && a.running)
                            });
                            let name = snapshot.as_ref().map_or_else(
                                || selected.clone(),
                                |s| agora_tui::split::decision_label(s, &selected, false),
                            );
                            let question =
                                say.text(key!("tui-stop-confirm"), &[("agent", Arg::Str(name))]);
                            if running && !confirmed(&mut Plain::new(&rx), &question, CONFIRM_WAIT)
                            {
                                notice = String::new();
                                draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                                continue;
                            }
                            // ADR-0057: an agent that started helpers asks whether they stop too; yes unless the user says no.
                            let helpers = snapshot.as_ref().map_or(0, |s| {
                                s.agents
                                    .iter()
                                    .filter(|a| a.running && a.parent_agent_id == selected)
                                    .count()
                            });
                            let with_helpers = helpers == 0 || {
                                let question = say.text(
                                    key!("tui-stop-helpers"),
                                    &[("count", Arg::Num(helpers as i64))],
                                );
                                Plain::new(&rx).key(&lines_of(&question), Duration::from_secs(30))
                                    != Some(b'n')
                            };
                            notice = match with_grant(
                                say,
                                &mut session,
                                &mut Plain::new(&rx),
                                (node, &scope, Site::SplitStop.commands()),
                                |s| s.stop_agent_with(node, local, helpers > 0 && with_helpers),
                            ) {
                                Tried::Done(Ok(())) => say.text(key!("tui-stopped"), &[]),
                                Tried::Done(Err(code)) => stop_error(say, code),
                                Tried::Declined => String::new(),
                                Tried::Line(l) => l,
                            };
                            dirty_since.get_or_insert_with(Instant::now);
                            draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                        }
                    }
                    PlainKey::Open
                        if snapshot
                            .as_ref()
                            .and_then(|s| {
                                start_unread(
                                    s,
                                    &selected,
                                    color,
                                    &read_whole,
                                    &text,
                                    agora_platform::terminal_size().unwrap_or((100, 30)),
                                )
                            })
                            .is_some() =>
                    {
                        // ADR-0057: Enter reads a start request that does not fit the panel, before anything else.
                        if let Some(a) = snapshot.as_ref().and_then(|s| {
                            start_unread(
                                s,
                                &selected,
                                color,
                                &read_whole,
                                &text,
                                agora_platform::terminal_size().unwrap_or((100, 30)),
                            )
                        }) {
                            if read_start(&a, &mut Plain::new(&rx), &text, viewer) {
                                read_whole.insert(a.approval_id.clone());
                            }
                        }
                        notice = String::new();
                        draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                    }
                    PlainKey::Open => {
                        if let (Some(s), false) = (&snapshot, selected.is_empty()) {
                            // The full-screen view reads the same terminal: stop watching it here first.
                            if let Some(p) = preview.take() {
                                p.close(&mut session);
                            }
                            let has_terminal = s.terminals.iter().any(|t| t.agent_id == selected);
                            let opened = if has_terminal {
                                attach(say, &mut session, s, &selected, &rx)
                            } else {
                                let agent =
                                    s.agents.iter().find(|a| a.agent_id == selected).cloned();
                                chat(say, &mut session, &selected, &rx, color, agent)
                            };
                            match opened {
                                Ok(true) => {
                                    say.err(key!("tui-lost"), &hub_arg);
                                    link_lost = true;
                                }
                                Ok(false) => notice = String::new(),
                                Err(code) => {
                                    notice = say.text(
                                        key!("tui-opening-failed"),
                                        &[("code", Arg::Str(code))],
                                    );
                                }
                            }
                            dirty_since.get_or_insert_with(Instant::now);
                            draw(&snapshot, &selected, &notice, cost, preview.as_ref());
                        }
                    }
                    PlainKey::Nothing => {}
                }
            }
            typing_lost |= session.take_typing_unsure();
            if link_lost {
                typing_lost |= session.typing_left_unsure();
                if away(None, &mut blind, &rx) {
                    return ExitCode::SUCCESS;
                }
                break;
            }
            // t-6444: a held-back certificate end passed: one fresh snapshot, as the console asks.
            if lapse_asked.due(session.cert_ends_held(), now_ms()) {
                dirty_since.get_or_insert_with(Instant::now);
            }
            if dirty_since.is_some()
                && refresh_due(last_refresh.elapsed(), session.typing_unanswered())
            {
                // The hub answers a new subscription with a fresh snapshot; events that come often are applied instead (`apply_live`).
                break;
            }
            if dirty_since.is_none() {
                last_refresh = Instant::now();
            }
        }
    }
}

/// The link is lost: waits 2 s before the next try. From here on what is typed is thrown away ([`Blind`]), in the console `c` or the
/// plain list. True for the quit key, or a terminal that is gone.
fn away(c: Option<&mut Console>, plain: &mut Blind, rx: &mpsc::Receiver<u8>) -> bool {
    let wait = Duration::from_secs(2);
    match c {
        Some(c) => {
            c.blind.start(std::mem::take(&mut c.parser));
            let (app, keys) = (&c.app, &mut c.quit_keys);
            c.blind.wait(rx, wait, &mut |k| {
                keys.get_or_insert_with(|| QuitKeys::new(app)).is(app, k)
            })
        }
        None => {
            plain.start(Parser::default());
            plain.wait(rx, wait, &mut plain_quit)
        }
    }
}

/// The console's shortest time between two frames: 60 a second, the ADR-0022 budget for a keystroke's echo.
const FRAME: Duration = Duration::from_millis(16);

/// A routine refresh replaces the session, and with it the numbers that match a keystroke to its reply: a refusal (and the hint to
/// allow typing) of a keystroke still in flight would be lost. So it waits until every typing reply has arrived, at most
/// [`REFRESH_PATIENCE`] longer than usual (a reply that never comes must not stop refreshing for good).
fn refresh_due(since_dirty: Duration, typing_unanswered: usize) -> bool {
    since_dirty >= Duration::from_millis(REFRESH_MS)
        && (typing_unanswered == 0
            || since_dirty >= Duration::from_millis(REFRESH_MS) + REFRESH_PATIENCE)
}

/// How much longer a refresh waits for typing replies.
const REFRESH_PATIENCE: Duration = Duration::from_secs(3);

/// What a new connection to the hub changes in the console's memory. Every one drops the pairing cards held from the last, which are
/// stale until the hub sends the ones waiting now. After a lost link ("Connecting…" or "lost, trying again" still shown; a routine
/// refresh keeps its own notice) that notice ends, what machines said about taking tasks may be old, and the role is asked again:
/// the hub ends a connection when the person's role or grants change (#1099).
fn connected_again(
    say: &Say,
    hub_arg: &[(&str, Arg)],
    notice: &mut String,
    give_lacking: &mut agora_tui::board::Lacking,
    pair: &mut agora_tui::pair::Book,
    role: &mut agora_tui::picker::Role,
) {
    let waiting = [
        key!("tui-connecting"),
        key!("tui-lost"),
        key!("tui-no-answer"),
        key!("tui-kept-off"),
    ];
    if waiting.iter().any(|k| *notice == say.text(k, hub_arg)) {
        notice.clear();
        give_lacking.clear();
        pair.lost();
        *role = agora_tui::picker::Role::Unknown;
    }
    pair.reset();
}

/// ADR-0106: what a new connection says of the person's role, kept in the console: the pairing answer and the picker's role (asking
/// `PairStatus` only when [`agora_tui::role::learn`] says so), and whether the window only watches (a viewer).
/// A conversation followed for a pane that has not the keyboard (M8.9).
struct Convo {
    agent: String,
    stream: u32,
    entries: Vec<ChatEntry>,
    failed: Option<Instant>,
}

/// The most entries a followed conversation keeps (a pane shows its last lines).
const CONVO_ENTRIES: usize = 500;

/// M8.9: follows the conversations of the chat agents in Conversation panes and in agent panes: opens a stream for one new on screen
/// (one per turn of the loop; a failed one is tried again after 5 s), closes those gone, and reads what came. `Err` when the link is
/// lost. Answers whether something to draw changed.
fn follow_convos(session: &mut Session, c: &mut Console) -> Result<bool, ()> {
    use agora_tui::layout::view::Draws;
    let Some(s) = c.snapshot.as_ref() else {
        return Ok(false);
    };
    let chat_agent = |id: &String| {
        s.agents.iter().any(|a| a.agent_id == *id && a.running)
            && !s.terminals.iter().any(|t| t.agent_id == *id)
    };
    let mut wanted: Vec<String> = c.app.agents_in(Draws::Conversation);
    // The agent in focus already has the chat pane's own stream (`follow_chat`): another agent pane of it needs none of its own.
    let focused = c.app.active_agent().map(str::to_string);
    wanted.extend(
        c.app
            .agents_in(Draws::Agent)
            .into_iter()
            .filter(|a| Some(a) != focused.as_ref()),
    );
    wanted.retain(chat_agent);
    wanted.sort();
    wanted.dedup();
    let mut changed = false;
    c.convos.retain(|cv| {
        let keep = wanted.contains(&cv.agent);
        if !keep && cv.stream != 0 {
            session.terminal_close(cv.stream);
        }
        changed |= !keep;
        keep
    });
    // t-10876: nothing is asked of an away machine; a conversation already read stays as it was until the machine is back.
    let due = wanted.iter().find(|a| {
        agora_tui::split::machine_away(s, a).is_none()
            && c.convos.iter().find(|cv| cv.agent == **a).is_none_or(|cv| {
                cv.stream == 0
                    && cv
                        .failed
                        .is_some_and(|at| at.elapsed() >= Duration::from_secs(5))
            })
    });
    if let Some(agent) = due.cloned() {
        let (node, local) = agent.split_once('/').unwrap_or(("", &agent));
        let (stream, failed) = match session.chat_open(node, local) {
            Ok(stream) => (stream, None),
            Err(_) => (0, Some(Instant::now())),
        };
        c.convos.retain(|cv| cv.agent != agent);
        c.convos.push(Convo {
            agent,
            stream,
            entries: Vec::new(),
            failed,
        });
    }
    for cv in c.convos.iter_mut().filter(|cv| cv.stream != 0) {
        // What came since the last turn, bounded so a busy agent never holds the loop.
        for _ in 0..64 {
            match session.chat_next(cv.stream, Duration::ZERO) {
                ChatEvent::Lines(lines, replace) => {
                    changed |= agora_tui::chat::merge(&mut cv.entries, lines, replace);
                    let extra = cv.entries.len().saturating_sub(CONVO_ENTRIES);
                    cv.entries.drain(..extra);
                }
                ChatEvent::Ended => {
                    session.terminal_close(cv.stream);
                    cv.stream = 0;
                    cv.failed = Some(Instant::now());
                    changed = true;
                    break;
                }
                ChatEvent::Quiet => break,
                ChatEvent::Lost => return Err(()),
            }
        }
    }
    Ok(changed)
}

/// When a panel that shows an agent's files last asked its machine, and the agent's `Session::changes_mark` then. `None`: ask now (the
/// person's refresh key).
#[derive(Clone, Copy, Debug)]
struct FilesAsked(Option<(u64, Instant)>);

impl FilesAsked {
    /// A machine is asked by itself at most this often for one agent.
    const AGAIN: Duration = Duration::from_secs(5);

    fn now(mark: u64) -> Self {
        Self(Some((mark, Instant::now())))
    }

    fn due(self, mark: u64) -> bool {
        self.0
            .is_none_or(|(then, at)| then != mark && at.elapsed() >= Self::AGAIN)
    }
}

/// A new session counts its marks from the start, so an answer kept from the one before could pass for a new one: every panel on screen
/// asks afresh.
fn forget_files(c: &mut Console) {
    c.changes.clear();
    c.listings.clear();
}

/// The person's refresh key: each panel on screen that shows files asks once more, keeping what it shows until the answer.
fn read_files_again(c: &mut Console) {
    for (.., asked) in &mut c.changes {
        asked.0 = None;
    }
    for (.., asked) in &mut c.listings {
        asked.0 = None;
    }
}

/// M8.9: keeps `c.changes` to the agents the Changes panels show, and asks one machine for a diff when an agent is new there or its
/// files may have changed since its last answer (`Session::changes_mark`; at most every 5 s each). Answers whether something to draw
/// changed, and whether it asked a machine.
fn refresh_changes(session: &mut Session, c: &mut Console) -> (bool, bool) {
    use agora_tui::panels::Changes;
    let shown = c.app.agents_in(agora_tui::layout::view::Draws::Changes);
    let before = c.changes.len();
    c.changes.retain(|(a, ..)| shown.contains(a));
    let changed = c.changes.len() != before;
    let Some(s) = c.snapshot.as_ref() else {
        return (changed, false);
    };
    let due = shown.iter().find(|a| {
        c.changes
            .iter()
            .find(|(id, ..)| id == *a)
            .is_none_or(|(_, _, asked)| asked.due(session.changes_mark(s, a)))
    });
    let Some(agent) = due.cloned() else {
        return (changed, false);
    };
    // Taken before the answer: what moves while the machine reads asks once more.
    let mark = session.changes_mark(s, &agent);
    let got = match agora_tui::client::place_of(s, &agent) {
        Some((node, target)) => match session.diff(&node, &target) {
            Ok(d) => Changes::Files(agora_tui::review::summary_of(&d)),
            Err(code) => Changes::Failed(code),
        },
        None => Changes::Nowhere,
    };
    c.changes.retain(|(a, ..)| *a != agent);
    c.changes.push((agent, got, FilesAsked::now(mark)));
    (true, true)
}

/// M8.9: keeps `c.listings` to the agents the Files and File manager panels show, and asks one machine for an agent's top folder (and
/// its diff, to mark the entries holding changes) when the agent is new there or files changed since, at most every 5 s. Returns
/// whether what the panels draw changed.
fn refresh_listings(session: &mut Session, c: &mut Console) -> bool {
    use agora_tui::layout::view::Draws;
    use agora_tui::panels::Listing;
    let mut shown = c.app.agents_in(Draws::Files);
    shown.extend(c.app.agents_in(Draws::Manager));
    shown.sort();
    shown.dedup();
    let before = c.listings.len();
    c.listings.retain(|(a, ..)| shown.contains(a));
    let changed = c.listings.len() != before;
    let Some(s) = c.snapshot.as_ref() else {
        return changed;
    };
    let due = shown.iter().find(|a| {
        c.listings
            .iter()
            .find(|(id, ..)| id == *a)
            .is_none_or(|(_, _, asked)| asked.due(session.changes_mark(s, a)))
    });
    let Some(agent) = due.cloned() else {
        return changed;
    };
    // Taken before the answer: what moves while the machine reads asks once more.
    let mark = session.changes_mark(s, &agent);
    let got = match agora_tui::client::place_of(s, &agent) {
        Some((node, place)) => match session.files_list(&node, &place, "") {
            Ok(entries) => {
                // The marks are a help: a diff that cannot be read leaves the entries unmarked.
                let paths: Vec<String> = session
                    .diff(&node, &place)
                    .map(|d| {
                        agora_tui::review::summary_of(&d)
                            .into_iter()
                            .map(|f| f.path)
                            .collect()
                    })
                    .unwrap_or_default();
                Listing::of(entries, &paths)
            }
            Err(code) => Listing::Failed(code),
        },
        None => Listing::Nowhere,
    };
    c.listings.retain(|(a, ..)| *a != agent);
    c.listings.push((agent, got, FilesAsked::now(mark)));
    true
}

/// ADR-0130: reads this person's own notices and, for owners and members, notices in their visible Review-enabled projects. Each
/// read replaces the rows. A refusal stops asking for that kind until the next link; a lost answer is retried at the next hint.
fn read_notices(session: &mut Session, c: &mut Console) {
    use agora_tui::traffic::Notice;
    // The hub can refuse access or an unknown command. A lost or late answer is retried at the next hint.
    let refused = |e: &ErrorInfo| e.code == "auth.forbidden" || e.code.starts_with("protocol.");
    let mut rows: Vec<Notice> = c.notices.clone();
    if !c.notices_refused.0 {
        match session.personal_notices() {
            Ok((list, flows)) => {
                rows.retain(|n| !n.personal);
                rows.extend(list.into_iter().map(|n| Notice {
                    notice_id: n.notice_id,
                    project_id: n.project_id,
                    task_id: n.task_id,
                    channel: String::new(),
                    personal: true,
                    accepted_ms: n.accepted_ms,
                    created_ms: n.created_ms,
                    flow: None,
                }));
                // ADR-0169 Amendment B: a flow's messages to this person, its flow's name and text as the owner's statement says.
                rows.extend(flows.into_iter().map(|n| Notice {
                    notice_id: n.notice_id,
                    project_id: n.project_id,
                    task_id: n.task_id,
                    channel: String::new(),
                    personal: true,
                    accepted_ms: n.created_ms,
                    created_ms: n.created_ms,
                    flow: Some(agora_tui::traffic::FlowSays {
                        name: n.flow_name,
                        text: n.text,
                    }),
                }));
            }
            Err(e) => c.notices_refused.0 |= refused(&e),
        }
    }
    let can_read_project_notices = matches!(
        session.person_role(),
        agora_protocol::v1::PersonRole::Owner | agora_protocol::v1::PersonRole::Member
    );
    if can_read_project_notices {
        let projects = c
            .snapshot
            .as_ref()
            .map(|s| s.review_enabled_project_ids.clone())
            .unwrap_or_default();
        retain_enabled_project_notices(&mut rows, &projects);
        for project in projects {
            if c.notices_refused.1 {
                break;
            }
            match session.project_notices(&project) {
                Ok(list) => {
                    drop_project_notices(&mut rows, &project);
                    rows.extend(list.into_iter().map(|n| Notice {
                        notice_id: n.notice_id,
                        project_id: n.project_id,
                        task_id: n.task_id,
                        channel: n.channel,
                        personal: false,
                        accepted_ms: n.accepted_ms,
                        created_ms: n.created_ms,
                        flow: None,
                    }));
                }
                Err(e) => {
                    if refused(&e) {
                        drop_project_notices(&mut rows, &project);
                        c.notices_refused.1 = true;
                        break;
                    }
                }
            }
        }
    } else {
        rows.retain(|n| n.personal);
    }
    c.notices = rows;
}

fn connected_role(session: &mut Session, c: &mut Console) {
    if let Some((owner, role)) = agora_tui::role::learn_on(session, c.pair.owner, c.role) {
        if owner != c.pair.owner {
            c.pair.set_owner(owner);
        }
        c.role = role;
    }
    c.app.viewer = session.person_role() == agora_protocol::v1::PersonRole::Viewer;
}

/// What a key typed in the plain list (no console) does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlainKey {
    /// Tab, j, k, arrows: the next or previous agent (only with a keyboard).
    Move,
    /// q or Ctrl-C (a plain byte in raw mode).
    Quit,
    /// ADR-0106: a key that changes something, in a viewer's list: it only says why not.
    Watching,
    /// y / n: answers the selected agent's request.
    Answer,
    /// f: starts an agent in a folder.
    Folder,
    /// a: asks another device to approve this one.
    Ask,
    /// v: approves another device.
    Devices,
    /// s: starts an agent.
    Start,
    /// u / U: resumes, or starts again.
    Resume,
    /// d: removes a closed agent.
    Forget,
    /// x: stops the agent.
    Stop,
    /// Enter: reads a start request whole, or opens the agent.
    Open,
    Nothing,
}

/// The plain list's keys, decided before anything is done: a viewer's (ADR-0106) that would change something (the hub would refuse
/// it and write the refusal down) only says why not; moving, quitting and opening stay theirs.
fn plain_key(viewer: bool, keys: bool, k: u8) -> PlainKey {
    match k {
        b'\t' | b'j' | b'k' | b'K' if keys => PlainKey::Move,
        3 | b'q' => PlainKey::Quit,
        _ if viewer && agora_tui::role::changes(char::from(k)) => PlainKey::Watching,
        b'y' | b'n' => PlainKey::Answer,
        b'f' => PlainKey::Folder,
        b'a' => PlainKey::Ask,
        b'v' => PlainKey::Devices,
        b's' => PlainKey::Start,
        b'u' | b'U' => PlainKey::Resume,
        b'd' => PlainKey::Forget,
        b'x' => PlainKey::Stop,
        b'\r' | b'\n' => PlainKey::Open,
        _ => PlainKey::Nothing,
    }
}

/// ADR-0106: the line a viewer's window shows for a key that changes something (it sends nothing: the hub would refuse it and write the
/// refusal down); `None` for any other key or person.
fn watching_notice(say: &Say, viewer: bool, k: char) -> Option<String> {
    (viewer && agora_tui::role::changes(k)).then(|| say.text(key!("tui-viewer-watching"), &[]))
}

/// What the console does after its loop ends.
enum Next {
    Quit,
    /// A fresh snapshot is due: connect again and come back.
    Reconnect,
    /// The link was lost: the same after a while, and what is typed until a live screen is drawn is thrown away.
    Lost,
}

/// Set when the keyboard's terminal is gone for good (its stdin ended or failed): every loop ends then. A client whose terminal
/// closed kept running, signed in and polling (the TUI review found six), since nothing read the end of its input.
static STDIN_GONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn terminal_gone() -> bool {
    STDIN_GONE.load(std::sync::atomic::Ordering::Acquire)
}

fn retain_enabled_project_notices(rows: &mut Vec<agora_tui::traffic::Notice>, projects: &[String]) {
    rows.retain(|n| {
        n.personal
            || projects
                .iter()
                .any(|p| agora_core::same_project(&n.project_id, p))
    });
}

fn drop_project_notices(rows: &mut Vec<agora_tui::traffic::Notice>, project: &str) {
    rows.retain(|n| n.personal || !agora_core::same_project(&n.project_id, project));
}

#[cfg(test)]
mod tests;

/// t-6158: what a refused code sign-in from another machine says. The hub never says whether the code or the screen password was
/// wrong (ADR-0067), so with a password sent both are named; a lockout says how long it lasts when the hub said so.
fn signin_refused_text(say: &Say, why: Option<SignInError>, password_sent: bool) -> String {
    match why {
        Some(SignInError::TooMany { wait_s: Some(s) }) => say.text(
            key!("tui-signin-too-many"),
            &[(
                "minutes",
                Arg::Num(i64::try_from(s.div_ceil(60).max(1)).unwrap_or(i64::MAX)),
            )],
        ),
        Some(SignInError::TooMany { wait_s: None }) => {
            say.text(key!("tui-signin-too-many-unsaid"), &[])
        }
        _ if password_sent => say.text(key!("tui-signin-failed-password"), &[]),
        _ => say.text(key!("tui-signin-failed"), &[]),
    }
}
