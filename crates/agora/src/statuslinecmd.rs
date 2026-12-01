//! ADR-0091 step 4: `agora agent statusline --window MINUTES:PERCENT:RESETS ... [--chain COMMAND]`, the status line command the node
//! gives a tool through the settings file it starts the tool with (`[status_line]`). The tool runs it in a shell with a JSON object on
//! standard input, often, and shows what it prints. It
//! - reads the input (at most [`MAX_INPUT`]), takes from it only each window's share used and reset time (`usage::status_windows`),
//!   and sends those numbers alone in one `agora/report_quota` line to the agent's socket with its run's token (`AGORA_AGENT_SOCKET`,
//!   `AGORA_REPORT_TOKEN`), on a connection of its own, within [`REPORT_BUDGET`]; nothing else of the input ever leaves this process;
//! - runs the person's own status line command (`--chain`, from their user-level settings) with the same input, byte for byte, and
//!   gives back what it prints and its exit code, so their status line looks as it did; with none, it prints nothing and exits 0.
//!
//! A missing variable, a socket that is not there or slow, an input with no limits (before the tool's first answer, or not on a plan)
//! only means nothing is reported: the chained command runs all the same.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::time::{Duration, Instant};

use agora_adapters::usage::{status_windows, QuotaRaw, StatusWindowPaths};
use serde_json::{json, Value};

/// The most of the standard input read (and given to the chained command).
const MAX_INPUT: u64 = 1024 * 1024;
/// How long reading the input may take.
const INPUT_WAIT: Duration = Duration::from_secs(2);
/// How long sending the report may take; the chained command runs meanwhile.
const REPORT_BUDGET: Duration = Duration::from_millis(500);
/// Set on the chained command: a reporter that finds it is one the person's own status line runs (a copied line), and does nothing,
/// so a status line can never report twice or chain itself round.
const NESTED_ENV: &str = "AGORA_STATUSLINE_NESTED";
/// The longest path in a `--window`, as the manifest allows.
const MAX_PATH: usize = agora_adapters::manifest::MAX_STATUS_PATH;

/// What the command line asks.
#[derive(Debug, Default, PartialEq, Eq)]
struct Ask {
    windows: Vec<StatusWindowPaths>,
    chain: Option<String>,
}

fn path_ok(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= MAX_PATH
        && p.split('.')
            .all(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

/// `None` for anything but the known flags, each with its value; at most [`agora_adapters::manifest::MAX_STATUS_WINDOWS`] windows.
fn parse(args: &[String]) -> Option<Ask> {
    let mut ask = Ask::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--window" => {
                let mut parts = it.next()?.splitn(3, ':');
                let raw = parts.next()?;
                let minutes = (!raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| raw.parse::<u64>().ok())
                    .flatten()
                    .filter(|&m| m > 0)?;
                let (percent, resets) = (parts.next()?, parts.next()?);
                if !path_ok(percent) || !path_ok(resets) {
                    return None;
                }
                ask.windows.push(StatusWindowPaths {
                    minutes,
                    percent: percent.to_string(),
                    resets: resets.to_string(),
                });
            }
            "--chain" if ask.chain.is_none() => ask.chain = Some(it.next()?.clone()),
            _ => return None,
        }
    }
    (ask.windows.len() <= agora_adapters::manifest::MAX_STATUS_WINDOWS).then_some(ask)
}

/// At most [`MAX_INPUT`] bytes of standard input, read on a thread of its own so an input that never ends costs at most `wait`.
fn read_input(wait: Duration) -> Vec<u8> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("agora-statusline-input".into())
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

/// The report line: the token and, per window, its length, share used and reset time. Nothing else.
fn line(token: &str, windows: &[QuotaRaw]) -> String {
    let windows: Vec<Value> = windows
        .iter()
        .map(|w| json!({"minutes": w.minutes, "percent": w.percent, "resets_ms": w.resets_ms}))
        .collect();
    let mut text = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": agora_node::mesh_server::REPORT_QUOTA_METHOD,
        "params": {"token": token, "windows": windows},
    })
    .to_string();
    text.push('\n');
    text
}

/// The windows found in `input` by `ask`, as the line to send; `None` when there is nothing to say.
fn report_of(ask: &Ask, input: &[u8], token: &str) -> Option<String> {
    let v: Value = serde_json::from_slice(input).ok()?;
    let windows = status_windows(&v, &ask.windows);
    (!windows.is_empty()).then(|| line(token, &windows))
}

/// Starts the person's own status line command in a shell, as the tool would have, with `input` on its standard input.
fn start_chain(command: &str, input: Vec<u8>) -> Option<std::process::Child> {
    let mut child = std::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .env(NESTED_ENV, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        // On a thread: a command that reads only part of a large input must not hold this one up.
        let _ = std::thread::Builder::new()
            .name("agora-statusline-chain".into())
            .spawn(move || {
                let _ = stdin.write_all(&input);
            });
    }
    Some(child)
}

fn run(args: &[String]) -> u8 {
    if std::env::var_os(NESTED_ENV).is_some() {
        return 0;
    }
    let Some(ask) = parse(args) else {
        return 0;
    };
    let input = read_input(INPUT_WAIT);
    let chain = ask
        .chain
        .as_deref()
        .and_then(|c| start_chain(c, input.clone()));
    let socket = std::env::var_os(agora_node::supervisor::REPORT_SOCKET_ENV);
    let token = std::env::var(agora_node::supervisor::REPORT_TOKEN_ENV).ok();
    if let (Some(socket), Some(token)) = (socket, token) {
        if let Some(text) = report_of(&ask, &input, &token) {
            let _ =
                crate::reportcmd::send(Path::new(&socket), &text, Instant::now() + REPORT_BUDGET);
        }
    }
    match chain {
        Some(mut child) => child
            .wait()
            .ok()
            .and_then(|s| s.code())
            .map_or(1, |c| u8::try_from(c).unwrap_or(1)),
        // A chained command that could not start: the status line goes blank, as the person's own failing command would make it.
        None if ask.chain.is_some() => 1,
        None => 0,
    }
}

/// The command: what the chained command printed and its exit code, or nothing and success.
pub(crate) fn statusline(args: &[String]) -> ExitCode {
    ExitCode::from(run(args))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    const FIVE: &str = "300:rate_limits.five_hour.used_percentage:rate_limits.five_hour.resets_at";
    const SEVEN: &str =
        "10080:rate_limits.seven_day.used_percentage:rate_limits.seven_day.resets_at";

    #[test]
    fn the_command_line_takes_only_its_flags_and_checked_paths() {
        let a = parse(&args(&["--window", FIVE, "--chain", "echo hi"])).unwrap();
        assert_eq!(a.windows.len(), 1);
        assert_eq!(a.windows[0].minutes, 300);
        assert_eq!(a.chain.as_deref(), Some("echo hi"));
        assert_eq!(parse(&args(&[])), Some(Ask::default()));
        for bad in [
            vec!["--window"],
            vec!["--window", "x:a:b"],
            vec!["--window", "300:a"],
            vec!["--window", "300:a..b:c"],
            vec!["--window", "300:a b:c"],
            vec!["--window", "300:$(id):c"],
            vec!["--chain", "a", "--chain", "b"],
            vec!["--other"],
        ] {
            assert!(parse(&args(&bad)).is_none(), "{bad:?}");
        }
        let five = ["--window", FIVE];
        let too_many: Vec<&str> = five.iter().copied().cycle().take(10).collect();
        assert!(parse(&args(&too_many)).is_none());
    }

    /// Only the token and the three numbers of each window found go out: never the session, the folder, the model, the cost or
    /// anything else of the input.
    #[test]
    fn the_report_carries_the_windows_numbers_and_nothing_else() {
        let ask = parse(&args(&["--window", FIVE, "--window", SEVEN])).unwrap();
        let input = json!({
            "session_id": "s-secret",
            "transcript_path": "/home/p/.claude/projects/x/s.jsonl",
            "cwd": "/home/p/work",
            "model": {"id": "m", "display_name": "M"},
            "cost": {"total_cost_usd": 1.5},
            "rate_limits": {
                "spend_limit": {"used_percentage": 99, "resets_at": 1_800_000_000u64, "limit_usd": 77.25},
                "five_hour": {"used_percentage": 42.5, "resets_at": 1_800_000_000u64, "plan": "max"},
                "seven_day": {"used_percentage": 7, "resets_at": 1_800_500_000_000u64}
            }
        })
        .to_string();
        let text = report_of(&ask, input.as_bytes(), "tok").unwrap();
        let sent: Value = serde_json::from_str(text.trim_end()).unwrap();
        assert_eq!(
            sent,
            json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_quota", "params": {"token": "tok", "windows": [
                {"minutes": 300, "percent": 42.5, "resets_ms": 1_800_000_000_000u64},
                {"minutes": 10080, "percent": 7.0, "resets_ms": 1_800_500_000_000u64},
            ]}})
        );
        for secret in [
            "s-secret",
            "transcript",
            "/home/p",
            "cost",
            "max",
            "display_name",
            "spend",
            "77.25",
            "99",
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }

    /// Before the tool's first answer (no `rate_limits`), a window left out, numbers that are not numbers: nothing, or only the
    /// windows that are whole.
    #[test]
    fn missing_or_hostile_values_send_nothing_of_that_window() {
        let ask = parse(&args(&["--window", FIVE, "--window", SEVEN])).unwrap();
        assert!(report_of(&ask, br#"{"session_id":"s"}"#, "t").is_none());
        assert!(report_of(&ask, b"not json", "t").is_none());
        assert!(report_of(&ask, b"", "t").is_none());
        let some = json!({"rate_limits": {
            "five_hour": {"used_percentage": "42", "resets_at": 1_800_000_000u64},
            "seven_day": {"used_percentage": 9, "resets_at": -5}
        }})
        .to_string();
        assert!(report_of(&ask, some.as_bytes(), "t").is_none());
        let one = json!({"rate_limits": {
            "five_hour": {"used_percentage": 1e300, "resets_at": 1_800_000_000u64}
        }})
        .to_string();
        // Out of range is the node's to clamp: the number goes as read, the node bounds it.
        assert!(report_of(&ask, one.as_bytes(), "t").is_some());
    }

    #[cfg(unix)]
    fn sh_on_path() -> bool {
        std::process::Command::new("sh")
            .arg("-c")
            .arg("true")
            .status()
            .is_ok_and(|s| s.success())
    }

    /// The chained command gets the input byte for byte and its exit code is given back.
    #[cfg(unix)]
    #[test]
    fn the_chained_command_gets_the_same_input_and_its_exit_code_is_kept() {
        if !sh_on_path() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-statusline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let got = dir.join("got");
        let input: Vec<u8> = b"{\"a\":\"\\u00e9 \xc3\xa9\",\n\"b\":[1,2]}\r\n\x00tail".to_vec();
        let mut child = start_chain(
            &format!(
                "cat > '{}'; printf %s \"$AGORA_STATUSLINE_NESTED\" > '{}'; exit 3",
                got.display(),
                dir.join("nested").display()
            ),
            input.clone(),
        )
        .unwrap();
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(3));
        assert_eq!(std::fs::read(&got).unwrap(), input);
        // A reporter the chained command would start finds this and does nothing (no report twice, no loop).
        assert_eq!(std::fs::read_to_string(dir.join("nested")).unwrap(), "1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f477_statusline_parse_rejects_plus_and_zero() {
        assert!(parse(&["--window".into(), "+300:a:b".into()]).is_none());
        assert!(parse(&["--window".into(), "0:a:b".into()]).is_none());
        assert!(parse(&["--window".into(), "300:a:b".into()]).is_some());
    }
}
