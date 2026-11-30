//! ADR-0118 step 4: the hooks file a kind's `[hooks]` asks for, against a golden file (only added, never edited).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agora_adapters::inject::{claude_settings_json, hooks_args};
use agora_adapters::Manifest;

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
        ("Stop", "idle", None),
    ];
    let events = v["hooks"].as_object().unwrap();
    assert_eq!(events.len(), want.len(), "{events:?}");
    for (event, state, matcher) in want {
        let entries = events[event].as_array().unwrap();
        assert_eq!(entries.len(), 1, "{event}");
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
