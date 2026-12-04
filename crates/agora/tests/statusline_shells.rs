//! t-823 (ADR-0091 step 4 on Windows): the status line command the node writes for Claude Code, run as a tool runs a command in Git
//! Bash (`bash -c`) and in PowerShell (`-Command`), from a folder whose name holds a space, a quote and `&`. The plan limits reach the
//! agent's socket (a stand-in for the node's) with the token and the two windows only, and the person's own status line prints after
//! it in the same kind of shell. No tool, account or token: the input is a status object like Claude Code's.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use agora_adapters::inject::{status_line_command, OwnStatusLine};
use agora_adapters::manifest::Manifest;
use agora_platform::StatusLineShell;

fn status_spec() -> agora_adapters::manifest::StatusLineSpec {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents/claude-code.toml");
    let m = Manifest::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        m.status_line
            .as_ref()
            .and_then(|s| s.windows_bash_env.as_deref()),
        Some("CLAUDE_CODE_GIT_BASH_PATH")
    );
    m.status_line.unwrap()
}

/// Listens on `socket` for one report and answers it; the line, or `None` after 30 s.
fn one_report(socket: &Path) -> mpsc::Receiver<String> {
    let listener = agora_platform::local_listen(socket).unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Ok(stream) = listener.accept() else {
            return;
        };
        let mut line = String::new();
        let _ = BufReader::new(stream.try_clone().unwrap()).read_line(&mut line);
        let mut w = stream;
        let _ = w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"accepted\":true}}\n");
        let _ = tx.send(line);
    });
    rx
}

#[test]
fn the_status_line_reports_and_chains_in_git_bash_and_in_powershell() {
    let spec = status_spec();
    let root =
        std::env::temp_dir().join(format!("agora t823 O'Connor & Sons {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let agora = root.join("agora.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_agora"), &agora).unwrap();

    let bash = PathBuf::from(r"C:\Program Files\Git\bin\bash.exe");
    let powershell = std::env::var_os("SystemRoot")
        .map(|w| PathBuf::from(w).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    // The shell, the person's own line in its language, and how the tool would start a command in it.
    let mut cases: Vec<(StatusLineShell, &str, Vec<&str>)> = Vec::new();
    if bash.is_file() {
        cases.push((
            StatusLineShell::GitBash(bash.clone()),
            r#"cat >/dev/null; printf 'own: %s\n' "it's $((1+1)) & more""#,
            vec!["-c"],
        ));
    }
    if let Some(ps) = powershell.filter(|p| p.is_file()) {
        cases.push((
            StatusLineShell::PowerShell(ps),
            r#"$null = [Console]::In.ReadToEnd(); Write-Output "own: it's $(1+1) & more""#,
            vec!["-NoProfile", "-NonInteractive", "-Command"],
        ));
    }
    assert!(
        !cases.is_empty(),
        "neither Git Bash nor Windows PowerShell here"
    );

    let input = serde_json::json!({
        "session_id": "s-secret",
        "cwd": r"C:\Users\p\work",
        "model": {"id": "m", "display_name": "M"},
        "cost": {"total_cost_usd": 1.5},
        "rate_limits": {
            "five_hour": {"used_percentage": 42.5, "resets_at": 1_800_000_000u64},
            "seven_day": {"used_percentage": 7, "resets_at": 1_800_500_000u64}
        }
    })
    .to_string();

    for (i, (shell, own, start)) in cases.into_iter().enumerate() {
        let exe = match &shell {
            StatusLineShell::GitBash(p) | StatusLineShell::PowerShell(p) => p.clone(),
            StatusLineShell::Posix => unreachable!("Windows only"),
        };
        let socket = root.join(format!("agent-{i}.sock"));
        let report = one_report(&socket);
        let own = OwnStatusLine {
            command: own.to_string(),
            padding: None,
            refresh_interval: None,
        };
        let command = status_line_command(&spec, &agora, Some(&own), &shell);
        let mut child = Command::new(&exe)
            .args(&start)
            .arg(&command)
            .env(agora_node::supervisor::REPORT_SOCKET_ENV, &socket)
            .env(agora_node::supervisor::REPORT_TOKEN_ENV, "tok")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let shown = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{shell:?}: {:?}\n{command}\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            shown.trim_end(),
            "own: it's 2 & more",
            "{shell:?}\n{command}"
        );
        let line = report
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| panic!("{shell:?}: no report\n{command}"));
        let sent: serde_json::Value = serde_json::from_str(line.trim_end()).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_quota", "params": {"token": "tok", "windows": [
                {"minutes": 300, "percent": 42.5, "resets_ms": 1_800_000_000_000u64},
                {"minutes": 10080, "percent": 7.0, "resets_ms": 1_800_500_000_000u64},
            ]}}),
            "{shell:?}"
        );
        for secret in ["s-secret", "work", "cost", "display_name"] {
            assert!(!line.contains(secret), "{secret} in {line}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}
