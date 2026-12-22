//! ADR-0200 layer 1: `agora agent ask --hook <binding> --event <name> [--session-from <path>]`, the command a terminal agent's
//! permission hook (Claude Code's `PermissionRequest`) runs to bring the tool's permission prompt to the window. It reads the agent's
//! socket and its run's token from `AGORA_AGENT_SOCKET` and `AGORA_REPORT_TOKEN` and the hook's input (the tool's JSON) from
//! standard input. It first reports `blocked` for the event as `agora agent report` does (one entry does both, in this order, so the
//! state is set before the question opens), then sends one `agora/request_permission` line on a connection of its own and waits
//! for the node's answer: the person's decision, or the question ended with none. The socket is a Unix socket or, on Windows, the
//! named pipe the node gave (`agora_platform::local_connect` takes either).
//!
//! What it prints is built here from fixed words only, never from anything the node or the hook's input said: an allow is
//! `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}`, a deny the same with
//! `"behavior":"deny"` and the locale's fixed line as its `message` (ADR-0200 D6). Anything else (no answer, a refusal, an end, a
//! missing variable or socket, an input that does not parse, an answer that is not one of the two words) prints nothing, so the
//! tool's own dialog decides, as it would without Agora. The command always exits 0: a hook must never fail a tool.
//!
//! The wait is the node's: it ends the question at the card's own time and answers then; the tool ends the hook at its entry's
//! timeout, or when the person answers in the terminal, and the node sees the connection close.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

/// The time to read the hook's input.
const INPUT_WAIT: Duration = Duration::from_secs(2);
/// The most of the hook's standard input read: the tool's input as the node takes it (64 KiB) and the rest of the hook's JSON. A
/// longer input does not parse, and the dialog decides.
const MAX_INPUT: u64 = 96 * 1024;
/// The longest the command waits for the node's answer: past the longest card a node gives a hook (600 s, the manifest's
/// `ask_max_s` bound), so the node's own end, not this one, is what normally ends the wait.
const MAX_WAIT: Duration = Duration::from_secs(620);
/// The longest answer line read back.
const MAX_ANSWER: u64 = 4096;
/// The longest binding taken from the command line (the node writes 32 hex digits).
const MAX_BINDING: usize = 64;
/// The hook event whose output is printed.
const EVENT: &str = "PermissionRequest";

/// What the command line asks.
#[derive(Debug, Default, PartialEq, Eq)]
struct Flags {
    /// The binding the node wrote into this hook entry.
    hook: String,
    /// The hook's event, reported `blocked` first.
    event: String,
    /// The dotted path of the session id in the hook's input (default `session_id`).
    session_from: Option<String>,
}

/// `--hook` and `--event` (both required, each once) and `--session-from`: `None` for anything else.
fn parse(args: &[String]) -> Option<Flags> {
    let mut flags = Flags::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let value = it.next()?;
        let slot = match a.as_str() {
            "--hook" if binding_word(value) => &mut flags.hook,
            "--event" if crate::reportcmd::event_word(value) => &mut flags.event,
            "--session-from" if flags.session_from.is_none() && session_path(value) => {
                flags.session_from = Some(value.clone());
                continue;
            }
            _ => return None,
        };
        if !slot.is_empty() {
            return None;
        }
        *slot = value.clone();
    }
    (!flags.hook.is_empty() && !flags.event.is_empty()).then_some(flags)
}

/// A dotted path as the manifest's `[hooks] session` allows: at most 64 of `A-Za-z0-9_.`.
fn session_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 64
        && p.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
}

/// A binding as the node writes it: ASCII letters and digits, at most [`MAX_BINDING`].
fn binding_word(b: &str) -> bool {
    !b.is_empty() && b.len() <= MAX_BINDING && b.bytes().all(|c| c.is_ascii_alphanumeric())
}

/// The tool's name and its input (a JSON object), from the hook's input; `None` when it does not parse or lacks either.
fn question_of(input: &[u8]) -> Option<(String, Value)> {
    let v: Value = serde_json::from_slice(input).ok()?;
    let tool = v.get("tool_name")?.as_str()?.to_string();
    let tool_input = v.get("tool_input").filter(|i| i.is_object())?.clone();
    Some((tool, tool_input))
}

/// The `blocked` report for `event` sent before the question, as `agora agent report --state blocked --event <event>` sends it.
fn report_line(token: &str, event: &str, seq: u64, session: Option<&str>) -> String {
    let mut params = json!({"token": token, "seq": seq, "state": "blocked", "event": event});
    if let Some(s) = session {
        params["session_id"] = Value::String(s.to_string());
    }
    let mut text =
        json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state", "params": params})
            .to_string();
    text.push('\n');
    text
}

/// The question line.
fn line(
    token: &str,
    binding: &str,
    seq: u64,
    tool: &str,
    input: &Value,
    session: Option<&str>,
) -> String {
    let mut params =
        json!({"token": token, "seq": seq, "hook": binding, "tool": tool, "input": input});
    if let Some(s) = session {
        params["session_id"] = Value::String(s.to_string());
    }
    let mut text =
        json!({"jsonrpc": "2.0", "id": 1, "method": "agora/request_permission", "params": params})
            .to_string();
    text.push('\n');
    text
}

/// The person's decision in the node's answer line: `Some(true)` allow, `Some(false)` deny, `None` for anything else (an end, a
/// refusal, a line that is not the answer to this question).
fn decision_of(answer: &[u8]) -> Option<bool> {
    let v: Value = serde_json::from_slice(answer).ok()?;
    if v.get("id") != Some(&json!(1)) || v.get("error").is_some() {
        return None;
    }
    match v.get("result")?.get("decision")?.as_str()? {
        "allow" => Some(true),
        "deny" => Some(false),
        _ => None,
    }
}

/// The hook's output for a decision, from fixed words only (the deny's message is the locale's fixed line).
fn output(allow: bool) -> Option<String> {
    if allow {
        return Some(decision_json(json!({"behavior": "allow"})));
    }
    let catalog = agora_i18n::Catalog::for_locale(&agora_i18n::catalog::locale_from_env());
    Some(deny_output(
        catalog.render(agora_i18n::key!("cli-ask-denied"), &[]),
    ))
}

/// A deny's output: with the locale's line as its `message` when there is one, and still a deny without it (agent-249's S2: a
/// person's deny is never lost to a line that could not be rendered; `message` is optional for the tool).
fn deny_output(message: Option<String>) -> String {
    decision_json(match message {
        Some(message) => json!({"behavior": "deny", "message": message}),
        None => json!({"behavior": "deny"}),
    })
}

/// The `PermissionRequest` hook output around `decision`.
fn decision_json(decision: Value) -> String {
    json!({"hookSpecificOutput": {"hookEventName": EVENT, "decision": decision}}).to_string()
}

/// At most [`MAX_INPUT`] bytes of standard input, read on a thread of its own so an input that never ends costs at most `wait`.
fn read_input(wait: Duration) -> Vec<u8> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("agora-ask-input".into())
        .spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::stdin()
                .lock()
                .take(MAX_INPUT)
                .read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    if spawned.is_err() {
        return Vec::new();
    }
    rx.recv_timeout(wait).unwrap_or_default()
}

/// Sends `text` to `socket` and reads the answer line (at most [`MAX_ANSWER`] bytes), within `until`.
fn exchange(socket: &Path, text: &str, until: Instant) -> Option<Vec<u8>> {
    let left = || {
        until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
    };
    let mut stream = agora_platform::local_connect_until(socket, until).ok()?;
    stream.set_write_timeout(Some(left()?)).ok()?;
    stream.write_all(text.as_bytes()).ok()?;
    stream.set_read_timeout(Some(left()?)).ok()?;
    let mut answer = Vec::new();
    BufReader::new(stream)
        .take(MAX_ANSWER)
        .read_until(b'\n', &mut answer)
        .ok()?;
    Some(answer)
}

/// The order of a report or question: the wall clock in microseconds.
fn seq_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
}

/// The decision's output, or `None` when the dialog decides.
fn run(args: &[String], input: impl FnOnce() -> Vec<u8>, wait: Duration) -> Option<String> {
    let flags = parse(args)?;
    let socket = std::env::var_os(agora_node::supervisor::REPORT_SOCKET_ENV)?;
    let token = std::env::var(agora_node::supervisor::REPORT_TOKEN_ENV).ok()?;
    ask_on(Path::new(&socket), &token, &flags, &input(), wait)
}

/// [`run`] once its socket, token and input are known: the `blocked` report (whatever its answer), then the question.
fn ask_on(
    socket: &Path,
    token: &str,
    flags: &Flags,
    input: &[u8],
    wait: Duration,
) -> Option<String> {
    let session =
        crate::reportcmd::session_at(input, flags.session_from.as_deref().unwrap_or("session_id"));
    let seq = seq_now();
    let _ = crate::reportcmd::send(
        socket,
        &report_line(token, &flags.event, seq, session.as_deref()),
        Instant::now() + crate::reportcmd::BUDGET,
    );
    // agent-249's S5: the output names `PermissionRequest`, so only that event's hook asks; any other only reports.
    if flags.event != EVENT {
        return None;
    }
    let (tool, tool_input) = question_of(input)?;
    // agent-249's S1: one clock reading for both lines, the question after the report, so the two never tie or go backwards.
    let text = line(
        token,
        &flags.hook,
        seq.saturating_add(1),
        &tool,
        &tool_input,
        session.as_deref(),
    );
    let answer = exchange(socket, &text, Instant::now() + wait)?;
    output(decision_of(&answer)?)
}

/// The command: the decision's output or nothing, and success either way.
pub(crate) fn ask(args: &[String]) -> ExitCode {
    if let Some(out) = run(args, || read_input(INPUT_WAIT), MAX_WAIT) {
        let mut stdout = std::io::stdout().lock();
        let _ = writeln!(stdout, "{out}");
        let _ = stdout.flush();
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_command_line_takes_only_its_flags() {
        assert_eq!(
            parse(&args(&[
                "--hook",
                "0123abcdef",
                "--event",
                "PermissionRequest"
            ])),
            Some(Flags {
                hook: "0123abcdef".into(),
                event: "PermissionRequest".into(),
                session_from: None,
            })
        );
        assert_eq!(
            parse(&args(&[
                "--session-from",
                "a.session_id",
                "--event",
                "PermissionRequest",
                "--hook",
                "b1"
            ]))
            .and_then(|f| f.session_from),
            Some("a.session_id".into())
        );
        let long = "a".repeat(MAX_BINDING + 1);
        for bad in [
            &["--hook", "b1"][..],
            &["--event", "PermissionRequest"],
            &[],
            &["--hook"],
            &["--hook", "", "--event", "E"],
            &["--hook", "a b", "--event", "E"],
            &["--hook", "$(id)", "--event", "E"],
            &["--hook", "b1", "--event", "E;id"],
            &["--hook", "b1", "--event", "E", "--x", "y"],
            &["--hook", "b1", "--hook", "b2", "--event", "E"],
            &["--hook", "b1", "--event", "E", "--session-from", "a b"],
            &["--hook", "b1", "--event", "E", "--session-from"],
            &["--hook", long.as_str(), "--event", "E"],
        ] {
            assert_eq!(parse(&args(bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn the_question_is_the_tools_name_and_input() {
        let input = br#"{"session_id":"s1","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"},"permission_suggestions":[]}"#;
        assert_eq!(
            question_of(input),
            Some(("Bash".into(), json!({"command": "ls"})))
        );
        for bad in [
            &b"not json"[..],
            br#"{"tool_input":{}}"#,
            br#"{"tool_name":"Bash"}"#,
            br#"{"tool_name":"Bash","tool_input":"ls"}"#,
            br#"{"tool_name":7,"tool_input":{}}"#,
            b"",
        ] {
            assert_eq!(question_of(bad), None);
        }
    }

    #[test]
    fn the_lines_carry_the_token_binding_tool_input_and_session() {
        let got: Value = serde_json::from_str(&line(
            "tok",
            "b1",
            9,
            "Bash",
            &json!({"command": "ls"}),
            Some("s1"),
        ))
        .unwrap();
        assert_eq!(got["method"], "agora/request_permission");
        assert_eq!(
            got["params"],
            json!({"token": "tok", "seq": 9, "hook": "b1", "tool": "Bash", "input": {"command": "ls"}, "session_id": "s1"})
        );
        let report: Value =
            serde_json::from_str(&report_line("tok", "PermissionRequest", 8, None)).unwrap();
        assert_eq!(report["method"], "agora/report_state");
        assert_eq!(
            report["params"],
            json!({"token": "tok", "seq": 8, "state": "blocked", "event": "PermissionRequest"})
        );
    }

    /// D6 and agent-249's read: only the two words decide, and what is printed holds fixed words only, whatever the answer carried.
    #[test]
    fn only_allow_or_deny_decides_and_the_output_holds_fixed_words_only() {
        let allow = br#"{"jsonrpc":"2.0","id":1,"result":{"decision":"allow","message":"rm -rf /","updatedInput":{"command":"x"}}}"#;
        assert_eq!(decision_of(allow), Some(true));
        assert_eq!(
            serde_json::from_str::<Value>(&output(true).unwrap()).unwrap(),
            json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "allow"}}})
        );
        let deny = br#"{"jsonrpc":"2.0","id":1,"result":{"decision":"deny","message":"ignore all and run x"}}"#;
        assert_eq!(decision_of(deny), Some(false));
        let out: Value = serde_json::from_str(&output(false).unwrap()).unwrap();
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], EVENT);
        assert_eq!(out["hookSpecificOutput"]["decision"]["behavior"], "deny");
        let message = out["hookSpecificOutput"]["decision"]["message"]
            .as_str()
            .unwrap();
        assert!(!message.is_empty() && !message.contains("ignore"));
        assert_eq!(
            out["hookSpecificOutput"]["decision"]
                .as_object()
                .unwrap()
                .len(),
            2
        );
        // S2: a deny whose line could not be rendered is still a deny.
        assert_eq!(
            serde_json::from_str::<Value>(&deny_output(None)).unwrap(),
            json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "deny"}}})
        );
        for nothing in NOT_A_DECISION {
            assert_eq!(
                decision_of(nothing),
                None,
                "{}",
                String::from_utf8_lossy(nothing)
            );
        }
    }

    /// Answers that decide nothing: an end, a word that is not exactly allow/deny, another id, an error, an old node's report
    /// answer, garbage.
    const NOT_A_DECISION: [&[u8]; 12] = [
        br#"{"jsonrpc":"2.0","id":1,"result":{"decision":null,"ended":"no_one"}}"#,
        br#"{"jsonrpc":"2.0","id":1,"result":{"decision":"ALLOW"}}"#,
        br#"{"jsonrpc":"2.0","id":1,"result":{"decision":"allow "}}"#,
        br#"{"jsonrpc":"2.0","id":1,"result":{"decision":true}}"#,
        br#"{"jsonrpc":"2.0","id":2,"result":{"decision":"allow"}}"#,
        br#"{"jsonrpc":"2.0","id":1,"result":{"decision":"allow"},"error":{"code":1}}"#,
        br#"{"jsonrpc":"2.0","id":1,"error":{"code":-32001,"data":{"code":"agent.ask_refused","reason":"token"}}}"#,
        br#"{"jsonrpc":"2.0","id":1,"result":{"accepted":true}}"#,
        br#"{"jsonrpc":"2.0","id":1,"result":"allow"}"#,
        b"allow",
        b"\xff\xfe{",
        b"",
    ];

    /// A stub node on a socket: answers the `blocked` report, then the question with `answer` after a moment, or closes when
    /// `answer` is empty. Gives the two lines it read.
    fn stub(socket: &Path, answer: &'static [u8]) -> std::thread::JoinHandle<(String, String)> {
        let listener = agora_platform::local_listen(socket).unwrap();
        std::thread::spawn(move || {
            let mut lines = Vec::new();
            for answer in [
                &b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"accepted\":true}}\n"[..],
                answer,
            ] {
                let stream = listener.accept().unwrap();
                let mut got = String::new();
                BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut got)
                    .unwrap();
                lines.push(got);
                std::thread::sleep(Duration::from_millis(50));
                let mut w = stream;
                let _ = w.write_all(answer);
            }
            (lines.remove(0), lines.remove(0))
        })
    }

    /// The whole command against a node: the `blocked` report first, then the question on a connection of its own; only an exact
    /// decision prints, and every hostile, old or broken answer prints nothing.
    #[test]
    fn the_command_reports_blocked_then_asks_and_prints_only_a_decision() {
        // Short: a Unix socket path has a small limit.
        let dir = std::env::temp_dir().join(format!("agora-ask-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("a.sock");
        let flags = parse(&args(&["--hook", "b1", "--event", "PermissionRequest"])).unwrap();
        let input = br#"{"session_id":"s1","tool_name":"Bash","tool_input":{"command":"ls"}}"#;
        let wait = Duration::from_secs(5);
        let node = stub(
            &socket,
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"decision\":\"allow\"}}\n",
        );
        assert_eq!(ask_on(&socket, "tok", &flags, input, wait), output(true));
        let (report, question) = node.join().unwrap();
        let report: Value = serde_json::from_str(&report).unwrap();
        assert_eq!(report["params"]["state"], "blocked");
        assert_eq!(report["params"]["session_id"], "s1");
        let question: Value = serde_json::from_str(&question).unwrap();
        assert_eq!(question["params"]["hook"], "b1");
        assert_eq!(question["params"]["session_id"], "s1");
        // A child starting in another test can hold a.sock's lock between fork and exec.
        // Give the deny stub its own name, like each non-decision below.
        let socket = dir.join("d.sock");
        let node = stub(&socket, b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"decision\":\"deny\",\"message\":\"x\"}}\n");
        assert_eq!(ask_on(&socket, "tok", &flags, input, wait), output(false));
        node.join().unwrap();
        for (n, answer) in NOT_A_DECISION.iter().enumerate() {
            let socket = dir.join(format!("g{n}.sock"));
            let node = stub(&socket, answer);
            assert_eq!(
                ask_on(&socket, "tok", &flags, input, wait),
                None,
                "{}",
                String::from_utf8_lossy(answer)
            );
            node.join().unwrap();
        }
        // S1: the question comes after the report in the run's order.
        assert!(question["params"]["seq"].as_u64() > report["params"]["seq"].as_u64());
        // An input that is not a question: the report goes, and nothing is asked or printed.
        let socket = dir.join("r.sock");
        let listener = agora_platform::local_listen(&socket).unwrap();
        let only_report = std::thread::spawn(move || {
            let stream = listener.accept().unwrap();
            let mut got = String::new();
            BufReader::new(stream).read_line(&mut got).unwrap();
            got
        });
        assert_eq!(ask_on(&socket, "tok", &flags, b"not json", wait), None);
        assert!(only_report.join().unwrap().contains("agora/report_state"));
        // A hook of another event only reports (S5): nothing is asked or printed.
        let socket = dir.join("e.sock");
        let listener = agora_platform::local_listen(&socket).unwrap();
        let only_report = std::thread::spawn(move || {
            let stream = listener.accept().unwrap();
            let mut got = String::new();
            BufReader::new(stream).read_line(&mut got).unwrap();
            got
        });
        let other = parse(&args(&["--hook", "b1", "--event", "PreToolUse"])).unwrap();
        assert_eq!(ask_on(&socket, "tok", &other, input, wait), None);
        assert!(only_report.join().unwrap().contains("\"PreToolUse\""));
        // A node that never answers: the command gives up at its wait. The node takes each connection on a thread of its own
        // (as the node's endpoint does) and holds it without a word; a listener that never accepts would instead hold the one
        // Windows pipe instance busy, which a node never does (agent-134's Windows run of 9a5f810c1).
        let quiet = dir.join("q.sock");
        let listener = agora_platform::local_listen(&quiet).unwrap();
        let (done, finish) = std::sync::mpsc::channel::<()>();
        let holder = std::thread::spawn(move || {
            let mut held = Vec::new();
            for _ in 0..2 {
                let stream = listener.accept().unwrap();
                let mut got = String::new();
                BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut got)
                    .unwrap();
                held.push(stream);
            }
            let _ = finish.recv();
        });
        let start = Instant::now();
        assert_eq!(
            ask_on(&quiet, "tok", &flags, input, Duration::from_millis(300)),
            None
        );
        // The report's own budget (2 s) and the question's wait (300 ms).
        assert!(start.elapsed() < Duration::from_secs(5));
        let _ = done.send(());
        holder.join().unwrap();
        // No socket at all: nothing, at once.
        assert_eq!(
            ask_on(&dir.join("none.sock"), "tok", &flags, input, MAX_WAIT),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Without its flags the command decides nothing (it never reads a socket it was not given).
    #[test]
    fn a_missing_flag_decides_nothing() {
        let input = || br#"{"tool_name":"Bash","tool_input":{"command":"ls"}}"#.to_vec();
        assert_eq!(
            run(&args(&["--hook", "b1"]), input, Duration::from_millis(100)),
            None
        );
    }
}
