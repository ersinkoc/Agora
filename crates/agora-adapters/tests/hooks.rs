//! ADR-0118 step 4: the hooks file a kind's `[hooks]` asks for, against a golden file (only added, never edited).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agora_adapters::inject::{
    claude_settings_json, codex_config_flags, codex_config_flags_for, hooks_args,
};
use agora_adapters::Manifest;
use agora_platform::HookShell;

/// The events ADR-0118 decision 9 first named for Claude Code (the shipped manifest adds `PermissionRequest`, its 2026-11-30 amendment).
const MANIFEST: &str = r#"
kind = "hooky"
display_name = "Hooky"
version = "1"
min_engine = 1
[process]
launch = ["hooky"]
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
session = "session_id"
[[hooks.event]]
name = "SessionStart"
state = "idle"
[[hooks.event]]
name = "UserPromptSubmit"
state = "working"
[[hooks.event]]
name = "PreToolUse"
state = "working"
[[hooks.event]]
name = "PostToolUse"
state = "working"
[[hooks.event]]
name = "Notification"
matcher = "permission_prompt"
state = "blocked"
[[hooks.event]]
name = "Stop"
state = "idle"
"#;

#[test]
fn the_claude_settings_file_matches_its_golden_copy_and_quotes_every_word() {
    let m = Manifest::parse(MANIFEST).unwrap();
    let h = m.hooks.as_ref().unwrap();
    // A path with a space and a quote: each word is one word for the shell.
    let written = claude_settings_json(h, Path::new("/opt/it's here/agora"));
    // A checkout may turn the file's line ends into CR LF (Windows): compared without them.
    let golden = include_str!("fixtures/hooks/claude_settings.json").replace("\r\n", "\n");
    assert_eq!(written.trim_end(), golden.trim_end());
    let v: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(
        v["hooks"]["Notification"][0]["matcher"],
        "permission_prompt"
    );
    assert!(v["hooks"]["Stop"][0].get("matcher").is_none());
    assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["timeout"], 5);
    assert_eq!(
        hooks_args(h, Path::new("/run/a.json")).unwrap(),
        ["--settings", "/run/a.json"]
    );
}

/// The shipped Claude Code manifest (checked on 2.1.332, ADR-0118 decision 9 and its amendment) asks for each of these events, once,
/// with the state it reports, and only the permission notification has a matcher.
#[test]
fn the_shipped_claude_code_manifest_reports_these_events() {
    let text = include_str!("../../../manifests/agents/claude-code.toml");
    let m = Manifest::parse(text).unwrap();
    let h = m.hooks.as_ref().expect("claude-code has [hooks]");
    let v: serde_json::Value =
        serde_json::from_str(&claude_settings_json(h, Path::new("/usr/local/bin/agora"))).unwrap();
    let want = [
        ("SessionStart", "idle", None),
        ("UserPromptSubmit", "working", None),
        ("PreToolUse", "working", None),
        ("PermissionRequest", "blocked", None),
        ("Notification", "blocked", Some("permission_prompt")),
        ("PostToolUse", "working", None),
        ("PostToolUseFailure", "working", None),
        ("Stop", "idle", None),
    ];
    let events = v["hooks"].as_object().unwrap();
    assert_eq!(events.len(), want.len(), "{events:?}");
    for (event, state, matcher) in want {
        let entries = events[event].as_array().unwrap();
        // t-6331: `Stop` also has the background stand, after the turn's own report.
        assert_eq!(
            entries.len(),
            if event == "Stop" { 2 } else { 1 },
            "{event}"
        );
        assert_eq!(
            entries[0].get("matcher").and_then(|m| m.as_str()),
            matcher,
            "{event}"
        );
        let command = entries[0]["hooks"][0]["command"].as_str().unwrap();
        assert!(
            command.contains(&format!(
                "--state {state} --event '{event}' --session-from 'session_id'"
            )),
            "{event}: {command}"
        );
    }
    assert_eq!(
        hooks_args(h, Path::new("/run/a.json")).unwrap(),
        ["--settings", "/run/a.json"]
    );
}

/// t-2321: Codex's hooks as `-c hooks.<Event>=[…]` arguments, against a golden file (only added, never edited): one argument per event
/// name in the manifest's order, a matcher only where one is given, every command the same report command as Claude Code's, quoted
/// for a POSIX shell and then as a TOML string (a path with a quote and a backslash stays one word and one string).
#[test]
fn every_powershell_hook_selects_its_shell_including_the_stand() {
    let text = MANIFEST
        .replace("min_engine = 1", "min_engine = 34")
        .replace(
            "session = \"session_id\"",
            "session = \"session_id\"\nstand = \"async_rewake\"\nstand_max_s = 120",
        )
        .replace(
            "name = \"Stop\"\nstate = \"idle\"",
            "name = \"Stop\"\nstate = \"idle\"\nmail = \"stop\"",
        );
    let spec = Manifest::parse(&text).unwrap().hooks.unwrap();
    let settings = agora_adapters::inject::claude_settings(
        Some((&spec, HookShell::PowerShell)),
        None,
        Path::new("C:\\Program O'Brien O’Neil\\agora.exe"),
    );
    let settings: serde_json::Value = serde_json::from_str(&settings).unwrap();
    let command = settings["hooks"]["SessionStart"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    assert!(
        command.starts_with("& 'C:\\Program O''Brien O’’Neil\\agora.exe'"),
        "{command}"
    );
    assert!(command.contains("--event 'SessionStart'"), "{command}");
    for entries in settings["hooks"].as_object().unwrap().values() {
        for entry in entries.as_array().unwrap() {
            assert_eq!(entry["hooks"][0]["shell"], "powershell");
        }
    }
    assert_eq!(
        settings["hooks"]["Stop"][1]["hooks"][0]["asyncRewake"],
        true
    );
}

#[test]
fn the_codex_arguments_match_their_golden_copy_and_quote_every_word() {
    let text = MANIFEST
        .replace("min_engine = 1", "min_engine = 19")
        .replace(
            "format = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]",
            "format = \"codex_config_flags\"",
        );
    let m = Manifest::parse(&text).unwrap();
    let h = m.hooks.as_ref().unwrap();
    let args = codex_config_flags(h, Path::new("/opt/it's \"here\"\\/agora"));
    let golden = include_str!("fixtures/hooks/codex_config_flags.txt").replace("\r\n", "\n");
    assert_eq!(args.join("\n"), golden.trim_end());
    assert_eq!(args.len(), 12);
    assert!(args.iter().step_by(2).all(|a| a == "-c"));
    // The two formats quote the same command, with the direct-child exec prefix only for Claude SessionStart.
    let settings: serde_json::Value = serde_json::from_str(&claude_settings_json(
        &Manifest::parse(MANIFEST).unwrap().hooks.unwrap(),
        Path::new("/opt/it's \"here\"\\/agora"),
    ))
    .unwrap();
    for pair in args.chunks(2) {
        let (key, value) = pair[1].split_once('=').unwrap();
        let event = key.strip_prefix("hooks.").unwrap();
        let parsed: toml::Value = toml::from_str(&format!("v = {value}")).unwrap();
        let list = parsed["v"].as_array().unwrap();
        let want = settings["hooks"][event].as_array().unwrap();
        assert_eq!(list.len(), want.len(), "{event}");
        for (got, want) in list.iter().zip(want) {
            assert_eq!(
                got.get("matcher").and_then(|m| m.as_str()),
                want.get("matcher").and_then(|m| m.as_str())
            );
            let hook = &got["hooks"][0];
            assert_eq!(hook["type"].as_str(), Some("command"));
            let claude = want["hooks"][0]["command"].as_str().unwrap();
            let command = if event == "SessionStart" {
                claude.strip_prefix("exec ").unwrap()
            } else {
                claude
            };
            assert_eq!(hook["command"].as_str(), Some(command));
            assert_eq!(hook["timeout"].as_integer(), Some(5));
        }
    }
}

/// The shipped Codex manifest (t-2321, ADR-0118 step 4) asks for each of these events, once, with the state it reports, no matcher,
/// and no `SessionStart` (which Codex runs only beside the first prompt); its arguments are the same for any agent of the node.
#[test]
fn the_shipped_codex_manifest_reports_these_events() {
    let m = Manifest::parse(include_str!("../../../manifests/agents/codex.toml")).unwrap();
    let h = m.hooks.as_ref().expect("codex has [hooks]");
    assert!(h.flag.is_empty());
    let agora = Path::new("/usr/local/bin/agora");
    let args = codex_config_flags(h, agora);
    let want = [
        ("UserPromptSubmit", "working"),
        ("PreToolUse", "working"),
        ("PermissionRequest", "blocked"),
        ("PostToolUse", "working"),
        ("Stop", "idle"),
        ("Interrupt", "idle"),
    ];
    assert_eq!(args.len(), want.len() * 2, "{args:?}");
    for (pair, (event, state)) in args.chunks(2).zip(want) {
        assert_eq!(pair[0], "-c");
        // t-6331: the `Stop` report stands by, with the stand's time as its timeout.
        let (stand, timeout) = if event == "Stop" {
            (" --stand 1800", 1800)
        } else {
            ("", 5)
        };
        assert_eq!(
            pair[1],
            format!(
                "hooks.{event}=[{{hooks=[{{type=\"command\",command=\"'/usr/local/bin/agora' agent report --state {state} --event '{event}' --session-from 'session_id'{stand}\",timeout={timeout}}}]}}]"
            )
        );
    }
    assert_eq!(codex_config_flags(h, agora), args, "the same every time");
}

/// t-2569 (ADR-0118 step 5): on Windows Codex runs a hook in PowerShell, so each command starts the node's program with `&`, every
/// word in single quotes with each quote doubled (the curly ones too, which PowerShell also reads as quotes), and the path without its
/// `\\?\` prefix; then a TOML string, as on Unix. Against a golden file (only added, never edited). The POSIX form is unchanged.
#[test]
fn the_codex_powershell_arguments_match_their_golden_copy() {
    let text = MANIFEST
        .replace("min_engine = 1", "min_engine = 19")
        .replace(
            "format = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]",
            "format = \"codex_config_flags\"",
        );
    let m = Manifest::parse(&text).unwrap();
    let h = m.hooks.as_ref().unwrap();
    let agora = Path::new(r"\\?\C:\Program Files\O'Brien’s\agora.exe");
    let args = codex_config_flags_for(h, agora, HookShell::PowerShell);
    let golden =
        include_str!("fixtures/hooks/codex_config_flags_powershell.txt").replace("\r\n", "\n");
    assert_eq!(args.join("\n"), golden.trim_end());
    // Without the prefix the arguments are the same, so the hash Codex keeps for its review stays the same.
    assert_eq!(
        codex_config_flags_for(
            h,
            Path::new(r"C:\Program Files\O'Brien’s\agora.exe"),
            HookShell::PowerShell
        ),
        args
    );
    // A share keeps its two leading backslashes.
    let unc = codex_config_flags_for(
        h,
        Path::new(r"\\?\UNC\srv\s\agora.exe"),
        HookShell::PowerShell,
    );
    assert!(
        unc[1].contains(r#"command="& '\\\\srv\\s\\agora.exe' agent report"#),
        "{}",
        unc[1]
    );
    // Each value is TOML whose command is the PowerShell line.
    for pair in args.chunks(2) {
        let (_, value) = pair[1].split_once('=').unwrap();
        let parsed: toml::Value = toml::from_str(&format!("v = {value}")).unwrap();
        let command = parsed["v"][0]["hooks"][0]["command"].as_str().unwrap();
        assert!(
            command
                .starts_with(r"& 'C:\Program Files\O''Brien’’s\agora.exe' agent report --state "),
            "{command}"
        );
    }
    // The POSIX form is what `codex_config_flags` gives.
    assert_eq!(
        codex_config_flags_for(h, Path::new("/opt/agora"), HookShell::Posix),
        codex_config_flags(h, Path::new("/opt/agora"))
    );
}

/// t-5183: on Windows Claude Code runs a hook in Git Bash (checked on 2.1.340), so the hooks file's commands keep the POSIX quoting
/// with the node's program written with `/` and without its `\\?\` prefix, the same however the node found its path. Unix is
/// unchanged: the POSIX form is `claude_settings_json`'s.
#[test]
fn the_claude_settings_file_for_git_bash_writes_the_program_with_slashes_and_posix_quotes() {
    use agora_adapters::inject::claude_settings;
    let m = Manifest::parse(MANIFEST).unwrap();
    let h = m.hooks.as_ref().unwrap();
    let agora = Path::new(r"\\?\C:\Program Files\O'Brien ü\agora.exe");
    let written = claude_settings(Some((h, HookShell::GitBash)), None, agora);
    let v: serde_json::Value = serde_json::from_str(&written).unwrap();
    let command = v["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    assert_eq!(
        command,
        r"'C:/Program Files/O'\''Brien ü/agora.exe' agent report --state working --event 'UserPromptSubmit' --session-from 'session_id'"
    );
    assert_eq!(
        claude_settings(
            Some((h, HookShell::GitBash)),
            None,
            Path::new(r"C:\Program Files\O'Brien ü\agora.exe")
        ),
        written,
        "without the prefix the file is the same"
    );
    let unc = claude_settings(
        Some((h, HookShell::GitBash)),
        None,
        Path::new(r"\\?\UNC\srv\s\agora.exe"),
    );
    assert!(
        unc.contains(r#""command": "'//srv/s/agora.exe' agent report"#),
        "{unc}"
    );
    assert_eq!(
        claude_settings(Some((h, HookShell::Posix)), None, Path::new("/opt/agora")),
        claude_settings_json(h, Path::new("/opt/agora"))
    );
}

/// t-19338: for a tool that starts a hook's program itself, the reports of a turn carry the program and its words apart, the same words
/// as the shell line's; the session's start keeps the shell line, which the node knows that report by, and so does a program whose path
/// holds what the tool would put its own value for.
#[test]
fn the_direct_settings_start_a_turns_reports_without_a_shell() {
    use agora_adapters::inject::{claude_settings, claude_settings_direct};
    let m = Manifest::parse(MANIFEST).unwrap();
    let h = m.hooks.as_ref().unwrap();
    let json = |s: String| serde_json::from_str::<serde_json::Value>(&s).unwrap();
    let agora = Path::new(r"\\?\C:\Program Files\O'Brien ü\agora.exe");
    let shell = json(claude_settings(Some((h, HookShell::GitBash)), None, agora));
    let direct = json(claude_settings_direct(
        (h, HookShell::GitBash),
        None,
        agora,
        None,
    ));
    let hook = &direct["hooks"]["UserPromptSubmit"][0]["hooks"][0];
    assert_eq!(hook["type"], "command");
    assert_eq!(hook["command"], r"C:\Program Files\O'Brien ü\agora.exe");
    assert_eq!(
        hook["args"],
        serde_json::json!([
            "agent",
            "report",
            "--state",
            "working",
            "--event",
            "UserPromptSubmit",
            "--session-from",
            "session_id"
        ])
    );
    let mut told = 0;
    for (name, entries) in direct["hooks"].as_object().unwrap() {
        let lines = shell["hooks"][name].as_array().unwrap();
        for (entry, line) in entries.as_array().unwrap().iter().zip(lines) {
            assert_eq!(entry.get("matcher"), line.get("matcher"), "{name}");
            let (hook, line) = (&entry["hooks"][0], &line["hooks"][0]);
            assert_eq!(hook["timeout"], line["timeout"], "{name}");
            if name == "SessionStart" || hook["async"] == true {
                assert_eq!(hook, line, "{name}");
                continue;
            }
            let words: Vec<&str> = hook["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| w.as_str().unwrap())
                .collect();
            let line = line["command"].as_str().unwrap().replace('\'', "");
            assert!(line.ends_with(&format!(" {}", words.join(" "))), "{line}");
            told += 1;
        }
    }
    assert!(told > 2);
    let odd = Path::new(r"C:\${user}\agora.exe");
    assert_eq!(
        claude_settings_direct((h, HookShell::GitBash), None, odd, None),
        claude_settings(Some((h, HookShell::GitBash)), None, odd)
    );
}
