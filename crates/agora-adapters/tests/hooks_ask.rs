//! ADR-0200 layer 1 (t-12291): the settings file of a kind whose permission prompt is brought to the window, against golden files (only
//! added, never edited). The permission event's entry runs `agora agent ask --hook <binding>` in place of its report, quoted by the same
//! code for the same shell, with the card's time and 10 s more as its timeout; every other entry is written as before, in its order.
//! Without a binding, or for a kind with no `ask`, the file is the one `claude_settings` writes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agora_adapters::inject::{claude_settings, claude_settings_asking, claude_settings_json};
use agora_adapters::manifest::{HookEvent, HookState};
use agora_adapters::Manifest;
use agora_platform::HookShell;

const BINDING: &str = "0123456789abcdef0123456789abcdef";

/// The events of `tests/hooks.rs`' manifest, with Claude Code's `PermissionRequest` asking and `PostToolUse` and `Stop` ending it.
const ASKING: &str = r#"
kind = "hooky"
display_name = "Hooky"
version = "1"
min_engine = 49
[process]
launch = ["hooky"]
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
session = "session_id"
ask_max_s = 120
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
name = "PermissionRequest"
state = "blocked"
ask = "permission"
[[hooks.event]]
name = "PostToolUse"
state = "working"
ask = "end"
[[hooks.event]]
name = "Notification"
matcher = "permission_prompt"
state = "blocked"
[[hooks.event]]
name = "Stop"
state = "idle"
ask = "end"
"#;

/// `tests/hooks.rs`' manifest: no event asks.
const PLAIN: &str = r#"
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
name = "PermissionRequest"
state = "blocked"
[[hooks.event]]
name = "Stop"
state = "idle"
"#;

fn golden(text: &str) -> String {
    // A checkout may turn the file's line ends into CR LF (Windows): compared without them.
    text.replace("\r\n", "\n").trim_end().to_string()
}

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn an_ask_kinds_settings_file_matches_its_golden_copy() {
    let spec = Manifest::parse(ASKING).unwrap().hooks.unwrap();
    let agora = Path::new("/opt/it's here/agora");
    let written =
        claude_settings_asking(Some((&spec, HookShell::Posix)), None, agora, Some(BINDING));
    assert_eq!(
        written.trim_end(),
        golden(include_str!("fixtures/hooks/claude_settings_ask.json"))
    );
    // Only the permission event's entry differs from the file without a binding: every other entry is the report as before.
    let asking = json(&written);
    let reporting = json(&claude_settings(
        Some((&spec, HookShell::Posix)),
        None,
        agora,
    ));
    let events = asking["hooks"].as_object().unwrap();
    assert_eq!(events.len(), reporting["hooks"].as_object().unwrap().len());
    for (event, entries) in events {
        if event == "PermissionRequest" {
            assert_ne!(entries, &reporting["hooks"][event]);
        } else {
            assert_eq!(entries, &reporting["hooks"][event], "{event}");
        }
    }
    // The ask's words are the report's, quoted by the same code: only the verb and its first flag differ.
    let ask = asking["hooks"]["PermissionRequest"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    let report = reporting["hooks"]["PermissionRequest"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    assert_eq!(
        ask,
        report.replace(
            "agent report --state blocked",
            &format!("agent ask --hook '{BINDING}'")
        )
    );
    // The card's longest time (`ask_max_s`) and 10 s more, never the report's 5 s.
    assert_eq!(
        asking["hooks"]["PermissionRequest"][0]["hooks"][0]["timeout"],
        130
    );
}

/// Condition 1: with no binding, or a binding that is no plain word, an ask kind's file is the one without; a kind with no `ask` gets
/// the same file with or without one, byte for byte.
#[test]
fn without_a_usable_binding_or_an_ask_the_file_is_unchanged() {
    let asking = Manifest::parse(ASKING).unwrap().hooks.unwrap();
    let agora = Path::new("/opt/agora");
    let reporting = claude_settings(Some((&asking, HookShell::Posix)), None, agora);
    assert!(!reporting.contains("agent ask"), "{reporting}");
    let long = "a".repeat(65);
    for bad in [
        None,
        Some(""),
        Some("a b"),
        Some("$(id)"),
        Some("ab'cd"),
        Some("ab-cd"),
        Some(long.as_str()),
    ] {
        assert_eq!(
            claude_settings_asking(Some((&asking, HookShell::Posix)), None, agora, bad),
            reporting,
            "{bad:?}"
        );
    }
    assert!(claude_settings_asking(
        Some((&asking, HookShell::Posix)),
        None,
        agora,
        Some(&"a".repeat(64))
    )
    .contains("agent ask"));
    let plain = Manifest::parse(PLAIN).unwrap().hooks.unwrap();
    for shell in [HookShell::Posix, HookShell::GitBash, HookShell::PowerShell] {
        assert_eq!(
            claude_settings_asking(Some((&plain, shell)), None, agora, Some(BINDING)),
            claude_settings(Some((&plain, shell)), None, agora),
            "{shell:?}"
        );
    }
    assert_eq!(
        claude_settings_asking(Some((&plain, HookShell::Posix)), None, agora, Some(BINDING)),
        claude_settings_json(&plain, agora)
    );
}

/// Condition 3: other entries of the permission event (a matcher's, before and after it) and of the other events (the turn's end and
/// its stand) are kept, in their order; only the asking entry runs the ask. A manifest cannot load with them (one `permission` event,
/// all entries of a name agreeing), so they are added to a loaded one: the writer itself replaces that one entry only.
#[test]
fn an_ask_kind_keeps_every_other_entry_of_the_same_event_in_order() {
    let text = r#"
kind = "hooky"
display_name = "Hooky"
version = "1"
min_engine = 49
[process]
launch = ["hooky"]
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
session = "session_id"
ask_max_s = 60
stand = "async_rewake"
stand_max_s = 120
[[hooks.event]]
name = "PermissionRequest"
state = "blocked"
ask = "permission"
[[hooks.event]]
name = "Stop"
state = "idle"
mail = "stop"
ask = "end"
"#;
    let mut spec = Manifest::parse(text).unwrap().hooks.unwrap();
    let other = |matcher: &str, state| HookEvent {
        name: "PermissionRequest".into(),
        matcher: Some(matcher.into()),
        state,
        mail: None,
        ask: None,
        call: None,
    };
    spec.event.insert(0, other("Bash", HookState::Blocked));
    spec.event.push(other("mcp__srv__.*", HookState::Working));
    let written = claude_settings_asking(
        Some((&spec, HookShell::Posix)),
        None,
        Path::new("/opt/agora"),
        Some("B1"),
    );
    assert_eq!(
        written.trim_end(),
        golden(include_str!(
            "fixtures/hooks/claude_settings_ask_beside.json"
        ))
    );
    assert_eq!(written.matches("agent ask").count(), 1, "{written}");
}

/// Condition 4: a kind whose permission event is its only hook, with no session path: one entry, the ask, and nothing else.
#[test]
fn an_ask_kind_whose_permission_event_has_no_other_entry() {
    let text = r#"
kind = "hooky"
display_name = "Hooky"
version = "1"
min_engine = 49
[process]
launch = ["hooky"]
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
ask_max_s = 30
[[hooks.event]]
name = "PermissionRequest"
state = "blocked"
ask = "permission"
"#;
    let spec = Manifest::parse(text).unwrap().hooks.unwrap();
    let written = claude_settings_asking(
        Some((&spec, HookShell::Posix)),
        None,
        Path::new("/opt/agora"),
        Some("b1b2"),
    );
    assert_eq!(
        written.trim_end(),
        golden(include_str!("fixtures/hooks/claude_settings_ask_only.json"))
    );
}

/// Condition 2 on Windows: in Git Bash the program is written with `/` and quoted for a POSIX shell; in PowerShell it is started with
/// `&`, every word in single quotes with each quote doubled (the curly ones too), and the entry selects that shell. In each, the ask is
/// the report's words with only the verb and its first flag changed.
#[test]
fn the_ask_entry_is_quoted_for_the_windows_shells_as_the_report_is() {
    let spec = Manifest::parse(ASKING).unwrap().hooks.unwrap();
    let agora = Path::new(r"\\?\C:\Program Files\O'Brien’s ü\agora.exe");
    for (shell, program) in [
        (
            HookShell::GitBash,
            r"'C:/Program Files/O'\''Brien’s ü/agora.exe'",
        ),
        (
            HookShell::PowerShell,
            r"& 'C:\Program Files\O''Brien’’s ü\agora.exe'",
        ),
    ] {
        let asking = json(&claude_settings_asking(
            Some((&spec, shell)),
            None,
            agora,
            Some(BINDING),
        ));
        let reporting = json(&claude_settings(Some((&spec, shell)), None, agora));
        let entry = &asking["hooks"]["PermissionRequest"][0]["hooks"][0];
        assert_eq!(
            entry["command"].as_str().unwrap(),
            format!(
                "{program} agent ask --hook '{BINDING}' --event 'PermissionRequest' --session-from 'session_id'"
            ),
            "{shell:?}"
        );
        assert_eq!(entry["timeout"], 130);
        let report = &reporting["hooks"]["PermissionRequest"][0]["hooks"][0];
        assert_eq!(
            entry["command"].as_str().unwrap(),
            report["command"].as_str().unwrap().replace(
                "agent report --state blocked",
                &format!("agent ask --hook '{BINDING}'")
            )
        );
        assert_eq!(entry.get("shell"), report.get("shell"), "{shell:?}");
        if shell == HookShell::PowerShell {
            assert_eq!(entry["shell"], "powershell");
        }
    }
}

/// t-12291 step 4: the shipped Claude Code manifest asks on `PermissionRequest` alone, with no matcher (every permission prompt), its
/// `PostToolUse` and `Stop` end an open prompt, and nothing else asks. Its card waits the node's approval expiry (600 s) and the hook
/// 10 s more. With a binding, only that one entry changes; the stand on `Stop` stays where it was.
#[test]
fn the_shipped_claude_code_manifest_asks_on_its_permission_prompt_only() {
    use agora_adapters::manifest::HookAsk;
    let text = include_str!("../../../manifests/agents/claude-code.toml");
    let m = Manifest::parse(text).unwrap();
    let spec = m.hooks.as_ref().unwrap();
    let (event, max_s) = spec.permission_ask().unwrap();
    assert_eq!(
        (event.name.as_str(), event.matcher.as_deref(), max_s),
        ("PermissionRequest", None, 600)
    );
    let asks: Vec<_> = spec
        .event
        .iter()
        .filter_map(|e| e.ask.map(|a| (e.name.as_str(), a)))
        .collect();
    assert_eq!(
        asks,
        [
            ("PermissionRequest", HookAsk::Permission),
            ("PostToolUse", HookAsk::End),
            ("PostToolUseFailure", HookAsk::End),
            ("Stop", HookAsk::End),
        ]
    );
    let agora = Path::new("/usr/local/bin/agora");
    let asking = json(&claude_settings_asking(
        Some((spec, HookShell::Posix)),
        None,
        agora,
        Some(BINDING),
    ));
    let reporting = json(&claude_settings_json(spec, agora));
    for (name, entries) in asking["hooks"].as_object().unwrap() {
        if name == "PermissionRequest" {
            let hook = &entries[0]["hooks"][0];
            assert_eq!(hook["timeout"], 610);
            assert!(hook["command"].as_str().unwrap().contains(&format!(
                "agent ask --hook '{BINDING}' --event 'PermissionRequest'"
            )));
            assert_eq!(entries.as_array().unwrap().len(), 1);
        } else {
            assert_eq!(entries, &reporting["hooks"][name], "{name}");
        }
    }
}
