//! ADR-0118: `agora agent report --state STATE [--event NAME] [--session-from PATH] [--seq N]`, the command a terminal agent's hooks
//! run to say its state. It reads the agent's socket and its run's token from `AGORA_AGENT_SOCKET` and `AGORA_REPORT_TOKEN`, sends one
//! `agora/report_state` line on a connection of its own, and waits for the answer. It prints nothing and always exits 0 within
//! [`BUDGET`], also when a variable is missing, the socket is not there or the report is refused: a hook must never block a tool, allow
//! one, or add text to the conversation.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

/// The whole command's time, reading the hook's input included.
const BUDGET: Duration = Duration::from_secs(2);
/// The most of the hook's standard input read (only with `--session-from`).
const MAX_INPUT: u64 = 64 * 1024;
/// The longest answer line read back.
const MAX_ANSWER: u64 = 4096;

/// What the command line asks.
#[derive(Debug, Default, PartialEq, Eq)]
struct Ask {
    state: String,
    session_from: Option<String>,
    seq: Option<u64>,
}

/// `None` for anything but the known flags, each with its value (`--event` is the hook's name, for the reader of the command line).
fn parse(args: &[String]) -> Option<Ask> {
    let mut ask = Ask::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--state" => ask.state = it.next()?.clone(),
            "--event" => {
                it.next()?;
            }
            "--session-from" => ask.session_from = Some(it.next()?.clone()),
            "--seq" => {
                let raw = it.next()?;
                let seq = (!raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| raw.parse::<u64>().ok())
                    .flatten()?;
                ask.seq = Some(seq);
            }
            _ => return None,
        }
    }
    (!ask.state.is_empty()).then_some(ask)
}

/// The string at the dotted `path` of the JSON `input` (`session_id`, `a.b`), if there is one.
fn session_at(input: &[u8], path: &str) -> Option<String> {
    let v: Value = serde_json::from_slice(input).ok()?;
    path.split('.')
        .try_fold(&v, |v, k| v.get(k))?
        .as_str()
        .map(str::to_string)
}

/// At most [`MAX_INPUT`] bytes of standard input, read on a thread of its own so an input that never ends costs at most `wait`.
fn read_input(wait: Duration) -> Vec<u8> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("agora-report-input".into())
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

/// The report line: the token, the state, the order and (when found) the session id.
fn line(token: &str, ask: &Ask, session: Option<&str>, seq: u64) -> String {
    let mut params = json!({"token": token, "state": ask.state, "seq": seq});
    if let Some(s) = session {
        params["session_id"] = Value::String(s.to_string());
    }
    let mut text =
        json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state", "params": params})
            .to_string();
    text.push('\n');
    text
}

/// Sends `text` to `socket` and reads the answer line, within `until`. The answer is not looked at: a refusal changes nothing here.
pub(crate) fn send(socket: &Path, text: &str, until: Instant) -> Option<()> {
    let left = || {
        until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
    };
    let mut stream = agora_platform::local_connect(socket).ok()?;
    stream.set_write_timeout(Some(left()?)).ok()?;
    stream.write_all(text.as_bytes()).ok()?;
    stream.set_read_timeout(Some(left()?)).ok()?;
    let mut answer = Vec::new();
    BufReader::new(stream)
        .take(MAX_ANSWER)
        .read_until(b'\n', &mut answer)
        .ok()?;
    Some(())
}

fn run(args: &[String]) -> Option<()> {
    let until = Instant::now() + BUDGET;
    let ask = parse(args)?;
    let socket = std::env::var_os(agora_node::supervisor::REPORT_SOCKET_ENV)?;
    let token = std::env::var(agora_node::supervisor::REPORT_TOKEN_ENV).ok()?;
    let session = ask.session_from.as_deref().and_then(|path| {
        let input = read_input(BUDGET / 2);
        session_at(&input, path)
    });
    let seq = ask.seq.unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
    });
    send(
        Path::new(&socket),
        &line(&token, &ask, session.as_deref(), seq),
        until,
    )
}

/// The command: always success, never a word.
pub(crate) fn report(args: &[String]) -> ExitCode {
    let _ = run(args);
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
                "--state",
                "working",
                "--event",
                "PreToolUse",
                "--session-from",
                "session_id",
                "--seq",
                "7"
            ])),
            Some(Ask {
                state: "working".into(),
                session_from: Some("session_id".into()),
                seq: Some(7)
            })
        );
        assert_eq!(
            parse(&args(&["--event", "Stop"])),
            None,
            "a state is needed"
        );
        assert_eq!(parse(&args(&["--state", "idle", "--resume", "x"])), None);
        assert_eq!(parse(&args(&["--state"])), None);
        assert_eq!(parse(&args(&["--state", "idle", "--seq", "-1"])), None);
    }

    #[test]
    fn the_session_id_is_read_at_its_dotted_path_only() {
        let input = br#"{"session_id":"abc","hook":{"session":"def"},"n":3}"#;
        assert_eq!(session_at(input, "session_id").as_deref(), Some("abc"));
        assert_eq!(session_at(input, "hook.session").as_deref(), Some("def"));
        assert_eq!(session_at(input, "n"), None);
        assert_eq!(session_at(input, "missing.path"), None);
        assert_eq!(session_at(b"not json", "session_id"), None);
    }

    #[test]
    fn one_line_is_sent_on_a_connection_of_its_own_and_a_silent_socket_costs_at_most_the_budget() {
        // Short: a Unix socket path has a small limit.
        let dir = std::env::temp_dir().join(format!("agora-rep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("a.sock");
        let listener = agora_platform::local_listen(&socket).unwrap();
        let ask = Ask {
            state: "blocked".into(),
            ..Ask::default()
        };
        let text = line("tok", &ask, Some("s1"), 42);
        let server = std::thread::spawn(move || {
            let stream = listener.accept().unwrap();
            let mut got = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut got)
                .unwrap();
            let mut w = stream;
            w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"accepted\":true}}\n")
                .unwrap();
            got
        });
        assert!(send(&socket, &text, Instant::now() + BUDGET).is_some());
        let got: Value = serde_json::from_str(&server.join().unwrap()).unwrap();
        assert_eq!(got["method"], "agora/report_state");
        assert_eq!(
            got["params"],
            json!({"token": "tok", "state": "blocked", "seq": 42, "session_id": "s1"})
        );
        // A socket that never answers: the command gives up within its budget.
        let quiet = dir.join("q.sock");
        let _listener = agora_platform::local_listen(&quiet).unwrap();
        let start = Instant::now();
        let _ = send(&quiet, &text, Instant::now() + Duration::from_millis(300));
        assert!(start.elapsed() < Duration::from_secs(2));
        // No socket at all: nothing, at once.
        assert!(send(&dir.join("none.sock"), &text, Instant::now() + BUDGET).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f477_report_parse_rejects_plus_in_seq() {
        assert!(parse(&["--state".into(), "idle".into(), "--seq".into(), "+1".into()]).is_none());
        assert!(parse(&["--state".into(), "idle".into(), "--seq".into(), "1".into()]).is_some());
    }
}
