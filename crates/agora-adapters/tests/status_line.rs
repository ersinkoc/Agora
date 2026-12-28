//! ADR-0091 step 4: the settings file a kind's `[status_line]` asks for: the status line command, the person's own one chained, and
//! nothing but `statusLine` (and `hooks` when the kind has them too).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agora_adapters::inject::{
    claude_settings, claude_settings_json, own_status_line, status_line_args, OwnStatusLine,
};
use agora_adapters::Manifest;

const MANIFEST: &str = r#"
kind = "statusy"
display_name = "Statusy"
version = "1"
min_engine = 10
[process]
launch = ["statusy"]
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
[[hooks.event]]
name = "Stop"
state = "idle"
[status_line]
format = "claude_settings_json"
flag = ["--settings", "{settings_file}"]
config_dir_env = "CLAUDE_CONFIG_DIR"
config_dir = "~/.claude"
user_settings = "settings.json"
[[status_line.window]]
percent = "rate_limits.five_hour.used_percentage"
resets = "rate_limits.five_hour.resets_at"
minutes = 300
[[status_line.window]]
percent = "rate_limits.seven_day.used_percentage"
resets = "rate_limits.seven_day.resets_at"
minutes = 10080
"#;

fn manifest() -> Manifest {
    Manifest::parse(MANIFEST).unwrap()
}

#[test]
fn the_file_holds_the_status_line_and_the_hooks_and_nothing_else() {
    let m = manifest();
    let (hooks, status) = (m.hooks.as_ref().unwrap(), m.status_line.as_ref().unwrap());
    let agora = Path::new("/opt/agora/agora");
    let own = OwnStatusLine {
        command: "~/bin/line.sh".into(),
        padding: Some(2),
        refresh_interval: Some(5),
    };
    let both: serde_json::Value = serde_json::from_str(&claude_settings(
        Some((hooks, agora_platform::HookShell::Posix)),
        Some((status, Some(&own), &agora_platform::StatusLineShell::Posix)),
        agora,
    ))
    .unwrap();
    let keys: Vec<&String> = both.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["hooks", "statusLine"]);
    // The hooks are what the hooks file alone holds.
    let alone: serde_json::Value =
        serde_json::from_str(&claude_settings_json(hooks, agora)).unwrap();
    assert_eq!(both["hooks"], alone["hooks"]);
    assert_eq!(
        both["statusLine"],
        serde_json::json!({
            "type": "command",
            "command": "'/opt/agora/agora' agent statusline --window '300:rate_limits.five_hour.used_percentage:rate_limits.five_hour.resets_at' --window '10080:rate_limits.seven_day.used_percentage:rate_limits.seven_day.resets_at' --chain '~/bin/line.sh'",
            "padding": 2,
            "refreshInterval": 5,
        })
    );
    // Without hooks and without a line of the person's own: the status line alone, no chain, no padding.
    let only: serde_json::Value = serde_json::from_str(&claude_settings(
        None,
        Some((status, None, &agora_platform::StatusLineShell::Posix)),
        agora,
    ))
    .unwrap();
    let keys: Vec<&String> = only.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["statusLine"]);
    assert_eq!(only["statusLine"].as_object().unwrap().len(), 2);
    assert!(!only["statusLine"]["command"]
        .as_str()
        .unwrap()
        .contains("--chain"));
    assert_eq!(
        status_line_args(status, Path::new("/d/hooks/agent-1.json")).unwrap(),
        ["--settings", "/d/hooks/agent-1.json"]
    );
}

/// The person's own status line: only `type = "command"` with a command; their padding and refresh only as small whole numbers.
#[test]
fn only_a_command_status_line_of_the_persons_own_is_chained() {
    let own = own_status_line(
        r#"{"statusLine": {"type": "command", "command": "line.sh", "padding": 0, "refreshInterval": "5"}, "env": {"X": "y"}}"#,
    )
    .unwrap();
    assert_eq!(
        own,
        OwnStatusLine {
            command: "line.sh".into(),
            padding: Some(0),
            refresh_interval: None
        }
    );
    for none in [
        "",
        "not json",
        r#"{"hooks": {}}"#,
        r#"{"statusLine": {"type": "static", "command": "x"}}"#,
        r#"{"statusLine": {"type": "command"}}"#,
        r#"{"statusLine": {"type": "command", "command": "   "}}"#,
        r#"{"statusLine": {"type": "command", "command": 3}}"#,
        r#"{"statusLine": {"type": "command", "command": "'/opt/agora' agent statusline --window '300:a:b'"}}"#,
    ] {
        assert!(own_status_line(none).is_none(), "{none}");
    }
    let long = format!(
        r#"{{"statusLine": {{"type": "command", "command": "{}"}}}}"#,
        "x".repeat(agora_adapters::inject::MAX_OWN_STATUS_COMMAND + 1)
    );
    assert!(own_status_line(&long).is_none());
}

/// ADR-0091 step 4: only the reporter itself is left out of the chain, the two words `agent statusline` each a word of its own, as
/// the node writes them (any shell). A person's own command that merely holds those letters inside its words (`my-agent
/// statusline.sh`) is theirs, and is chained.
#[test]
fn a_persons_own_command_that_merely_holds_the_reporters_words_is_chained() {
    // The control: the node's own reporter, copied from a settings file the node wrote, is never chained to itself.
    for reporter in [
        r#"{"statusLine": {"type": "command", "command": "'/opt/agora' agent statusline --window '300:a:b' --chain 'line.sh'"}}"#,
        r#"{"statusLine": {"type": "command", "command": "& 'C:\\Program Files\\agora\\agora.exe' agent statusline --window '300:a:b'; exit $LASTEXITCODE"}}"#,
    ] {
        assert!(own_status_line(reporter).is_none(), "{reporter}");
    }
    for (settings, command) in [
        (
            r#"{"statusLine": {"type": "command", "command": "my-agent statusline.sh --fast"}}"#,
            "my-agent statusline.sh --fast",
        ),
        (
            r#"{"statusLine": {"type": "command", "command": "python agent statusline.py"}}"#,
            "python agent statusline.py",
        ),
    ] {
        let own = own_status_line(settings)
            .unwrap_or_else(|| panic!("the person's own line is chained: {settings}"));
        assert_eq!(own.command, command);
    }
}

/// A command with quotes, spaces, `$` and a newline reaches the reporter as one argument, exactly, through a POSIX shell.
#[cfg(unix)]
#[test]
fn the_chained_command_survives_the_shell_as_one_word() {
    // Imported here: only this Unix-only test uses it, so a `use` at the top is unused on Windows and fails clippy there.
    use agora_adapters::inject::status_line_command;

    let have_sh = std::process::Command::new("sh")
        .args(["-c", "true"])
        .status()
        .is_ok_and(|s| s.success());
    if !have_sh {
        return;
    }
    let dir = std::env::temp_dir().join(format!("agora-statusline-quote-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A stand-in for `agora` that prints each argument on its own line, NUL-ended; written by a shell (no ETXTBSY from this process).
    let args = dir.join("args");
    assert!(std::process::Command::new("sh")
        .arg("-c")
        .arg("printf '#!/bin/sh\\nfor a; do printf \"%%s\\\\0\" \"$a\"; done\\n' > \"$1\"; chmod 755 \"$1\"")
        .arg("sh")
        .arg(&args)
        .status()
        .unwrap()
        .success());
    let m = manifest();
    let tricky = "echo \"it's $HOME\" 'a b'; printf '%s\\n' `id -u`\nexit 3";
    let own = OwnStatusLine {
        command: tricky.into(),
        padding: None,
        refresh_interval: None,
    };
    let command = status_line_command(
        m.status_line.as_ref().unwrap(),
        &args,
        Some(&own),
        &agora_platform::StatusLineShell::Posix,
    );
    let out = std::process::Command::new("sh")
        .args(["-c", &command])
        .output()
        .unwrap();
    let words: Vec<String> = out
        .stdout
        .split(|b| *b == 0)
        .filter(|w| !w.is_empty())
        .map(|w| String::from_utf8(w.to_vec()).unwrap())
        .collect();
    assert_eq!(
        words,
        [
            "agent",
            "statusline",
            "--window",
            "300:rate_limits.five_hour.used_percentage:rate_limits.five_hour.resets_at",
            "--window",
            "10080:rate_limits.seven_day.used_percentage:rate_limits.seven_day.resets_at",
            "--chain",
            tricky
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn windows_status_commands_keep_paths_and_chain_shell_syntax_separate() {
    use agora_platform::StatusLineShell;
    use std::path::PathBuf;
    let m = Manifest::parse(MANIFEST).unwrap();
    let spec = m.status_line.as_ref().unwrap();
    let agora = Path::new(r"\\?\C:\Program Files\O'Connor & Sons\agora.exe");
    let own = OwnStatusLine {
        command: "$name = \"O'Connor & Sons\"; Write-Output $name".into(),
        padding: Some(2),
        refresh_interval: Some(5),
    };
    let bash = StatusLineShell::GitBash(PathBuf::from(r"C:\Program Files\Git\bin\bash.exe"));
    let ps = StatusLineShell::PowerShell(PathBuf::from(r"C:\Program Files\PowerShell\7\pwsh.exe"));

    for (shell, prefix, chain) in [
        (
            &bash,
            r"'C:/Program Files/O'\''Connor & Sons/agora.exe' agent statusline",
            "--chain-shell bash 'C:/Program Files/Git/bin/bash.exe'",
        ),
        (
            &ps,
            "& 'C:/Program Files/O''Connor & Sons/agora.exe' agent statusline",
            "--chain-shell powershell 'C:/Program Files/PowerShell/7/pwsh.exe'",
        ),
    ] {
        let settings: serde_json::Value = serde_json::from_str(&claude_settings(
            None,
            Some((spec, Some(&own), shell)),
            agora,
        ))
        .unwrap();
        assert_eq!(settings.as_object().unwrap().len(), 1);
        assert_eq!(settings["statusLine"]["padding"], 2);
        assert_eq!(settings["statusLine"]["refreshInterval"], 5);
        let command = settings["statusLine"]["command"].as_str().unwrap();
        assert!(command.starts_with(prefix), "{command}");
        assert!(command.contains(chain), "{command}");
        assert!(command.contains("--chain-hex 246e616d65"), "{command}");
        assert!(!command.contains("$name"), "{command}");
    }
}

/// F2454 (agent-86's audit of 2d2df3f63): PowerShell takes the typographic quotes U+2018..U+201B as single quotes too, so a path holding
/// one (a Windows user name like "O’Connor", under which the program lives) ended its '…' word early. Each is doubled now, as `'` is;
/// Git Bash's quoting has no such characters and keeps them as they are.
#[test]
fn every_powershell_single_quote_in_a_path_is_doubled() {
    use agora_adapters::inject::status_line_command;
    use agora_platform::StatusLineShell;
    use std::path::PathBuf;
    let m = Manifest::parse(MANIFEST).unwrap();
    let spec = m.status_line.as_ref().unwrap();
    let ps = StatusLineShell::PowerShell(PathBuf::from(
        r"C:\Users\Ann‘Bee\AppData\Local\Microsoft\WindowsApps\pwsh.exe",
    ));
    let agora = Path::new(r"C:\Users\O’Connor ‚x‛ 'y'\AppData\Local\Programs\agora\agora.exe");
    let own = OwnStatusLine {
        command: "Write-Output ok".into(),
        padding: None,
        refresh_interval: None,
    };
    let command = status_line_command(spec, agora, Some(&own), &ps);
    assert!(
        command.starts_with(
            "& 'C:/Users/O’’Connor ‚‚x‛‛ ''y''/AppData/Local/Programs/agora/agora.exe' agent statusline"
        ),
        "{command}"
    );
    assert!(
        command.contains(
            "--chain-shell powershell 'C:/Users/Ann‘‘Bee/AppData/Local/Microsoft/WindowsApps/pwsh.exe'"
        ),
        "{command}"
    );
    // Git Bash: POSIX quoting, where only `'` is special.
    let bash = StatusLineShell::GitBash(PathBuf::from(r"C:\Program Files\Git\bin\bash.exe"));
    let command = status_line_command(spec, agora, None, &bash);
    assert!(
        command.starts_with(
            r"'C:/Users/O’Connor ‚x‛ '\''y'\''/AppData/Local/Programs/agora/agora.exe' agent statusline"
        ),
        "{command}"
    );
}
