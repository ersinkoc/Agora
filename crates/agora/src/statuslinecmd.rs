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
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};

use agora_platform::StatusLineShell;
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
    /// t-823: the shell the tool runs its status line in on Windows (`--chain-shell`), to run the chained command in; `sh` otherwise.
    chain_shell: Option<StatusLineShell>,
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
            // t-823 (Windows): the person's command as hex, so neither Git Bash nor PowerShell reads its quoting on the way here.
            "--chain-hex" if ask.chain.is_none() => ask.chain = Some(decode_chain(it.next()?)?),
            "--chain-shell" if ask.chain_shell.is_none() => {
                let kind = it.next()?;
                let path = PathBuf::from(it.next()?);
                if !path.is_absolute() {
                    return None;
                }
                ask.chain_shell = Some(match kind.as_str() {
                    "bash" => StatusLineShell::GitBash(path),
                    "powershell" => StatusLineShell::PowerShell(path),
                    _ => return None,
                });
            }
            _ => return None,
        }
    }
    (ask.windows.len() <= agora_adapters::manifest::MAX_STATUS_WINDOWS
        && (ask.chain_shell.is_none() || ask.chain.is_some()))
    .then_some(ask)
}

/// `--chain-hex`: an even number of hex digits naming UTF-8 text with no NUL, at most
/// [`agora_adapters::inject::MAX_OWN_STATUS_COMMAND`] bytes.
fn decode_chain(encoded: &str) -> Option<String> {
    let (pairs, rest) = encoded.as_bytes().as_chunks::<2>();
    if !rest.is_empty() || pairs.len() > agora_adapters::inject::MAX_OWN_STATUS_COMMAND {
        return None;
    }
    let digit = |b: u8| char::from(b).to_digit(16).map(|d| d as u8);
    let bytes = pairs
        .iter()
        .map(|[a, b]| Some(digit(*a)? * 16 + digit(*b)?))
        .collect::<Option<Vec<_>>>()?;
    let text = String::from_utf8(bytes).ok()?;
    (!text.contains('\0')).then_some(text)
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

/// Starts the person's own status line command in `shell`, as the tool would have, with `input` on its standard input.
fn start_chain(
    shell: &StatusLineShell,
    command: &str,
    input: Vec<u8>,
) -> Option<std::process::Child> {
    let mut child = shell
        .chain_command(command)?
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
    let chain = ask.chain.as_deref().and_then(|c| {
        start_chain(
            ask.chain_shell.as_ref().unwrap_or(&StatusLineShell::Posix),
            c,
            input.clone(),
        )
    });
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
            &StatusLineShell::Posix,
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

    /// t-823: the person's command as hex comes back exactly (quotes of both shells, a line break, non-ASCII), with its shell; a
    /// malformed hex, a relative shell path or a shell without a command is refused.
    #[test]
    fn windows_chain_arguments_round_trip_quotes_and_unicode() {
        let path = std::env::temp_dir().join("Program Files").join("pwsh.exe");
        let text = "\"unterminated in the other shell' – $variable\"\n";
        let encoded: String = text.bytes().map(|b| format!("{b:02x}")).collect();
        let ask = parse(&args(&[
            "--chain-hex",
            &encoded,
            "--chain-shell",
            "powershell",
            path.to_str().unwrap(),
        ]))
        .unwrap();
        assert_eq!(ask.chain.as_deref(), Some(text));
        assert_eq!(ask.chain_shell, Some(StatusLineShell::PowerShell(path)));
        for bad in [
            vec!["--chain-hex", "0"],
            vec!["--chain-hex", "gg"],
            vec!["--chain-hex", "00"],
            vec!["--chain-hex", "ff"],
            vec![
                "--chain-hex",
                "6869",
                "--chain-shell",
                "bash",
                "bin/bash.exe",
            ],
            vec!["--chain-hex", "6869", "--chain-shell", "zsh", "/bin/zsh"],
            vec!["--chain-shell", "bash", "/bin/bash"],
        ] {
            assert!(parse(&args(&bad)).is_none(), "{bad:?}");
        }
    }

    /// t-823 on Windows: the chained command runs in the tool's own kind of shell (Git Bash, PowerShell), gets the input, and its
    /// exit code comes back; the nesting mark reaches it, so a reporter it starts does nothing.
    #[cfg(windows)]
    #[test]
    fn a_chained_command_runs_in_git_bash_and_in_powershell() {
        let dir = std::env::temp_dir().join(format!("agora statusline {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = b"{\"rate_limits\":{}}".to_vec();
        let bash = std::path::PathBuf::from(r"C:\Program Files\Git\bin\bash.exe");
        if bash.is_file() {
            let (got, nested) = (dir.join("got-bash"), dir.join("nested-bash"));
            let slash = |p: &Path| p.display().to_string().replace('\\', "/");
            let mut child = start_chain(
                &StatusLineShell::GitBash(bash),
                &format!(
                    "cat > '{}'; printf %s \"$AGORA_STATUSLINE_NESTED\" > '{}'; exit 3",
                    slash(&got),
                    slash(&nested)
                ),
                input.clone(),
            )
            .unwrap();
            assert_eq!(child.wait().unwrap().code(), Some(3));
            assert_eq!(std::fs::read(&got).unwrap(), input);
            assert_eq!(std::fs::read_to_string(&nested).unwrap(), "1");
        }
        let windir = std::env::var_os("SystemRoot").map(std::path::PathBuf::from);
        let ps = windir.map(|w| w.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        if let Some(ps) = ps.filter(|p| p.is_file()) {
            let got = dir.join("got-ps");
            let script = format!(
                "$text = [Console]::In.ReadToEnd(); Set-Content -NoNewline -LiteralPath '{}' -Value \"$text|$env:AGORA_STATUSLINE_NESTED\"; exit 4",
                got.display()
            );
            let mut child =
                start_chain(&StatusLineShell::PowerShell(ps), &script, input.clone()).unwrap();
            assert_eq!(child.wait().unwrap().code(), Some(4));
            assert_eq!(
                std::fs::read_to_string(&got).unwrap(),
                format!("{}|1", String::from_utf8(input).unwrap())
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f477_statusline_parse_rejects_plus_and_zero() {
        assert!(parse(&["--window".into(), "+300:a:b".into()]).is_none());
        assert!(parse(&["--window".into(), "0:a:b".into()]).is_none());
        assert!(parse(&["--window".into(), "300:a:b".into()]).is_some());
    }
}
