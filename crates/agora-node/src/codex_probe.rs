//! ADR-0122 Amendment B decision 5: whether a Codex version loads a node's plugin from its plugin cache through the manifest's flag,
//! checked offline the first time the node sees that version. A scratch Codex home holds a test plugin only; `codex app-server` is
//! asked `initialize` then `skills/list`, once with the flag (the plugin's skill must be listed, under the plugin's name) and once
//! without it (it must not be: a Codex that loads every cached plugin would give an agent's skills to the person's other sessions).
//! No login, no network, nothing of the person's own Codex home: the process gets only `PATH` and its scratch home.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use agora_protocol::v1;

/// The agent name of the test plugin (`shared-with-agents-probe`) and the skill it holds.
const PLUGIN_AGENT: &str = "probe";
const SKILL: &str = "agora-probe";
/// How long the probe waits for the program at each step.
const WAIT: Duration = Duration::from_secs(10);
/// Variables a program on Windows needs to start at all, passed on when the node has them (none of them is a Codex setting).
const SYSTEM_VARS: [&str; 4] = ["SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT"];

/// The version a Codex program says for itself (`--version`, such as `codex-cli 0.174.0`): its first line, printable ASCII of at most
/// 64 bytes, or `None` when it says nothing such in time.
pub fn version(program: &str) -> Option<String> {
    let mut cmd = command(program, None);
    cmd.arg("--version");
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let lines = lines_of(&mut child);
    let line = lines.recv_timeout(WAIT).ok();
    stop(child);
    let line = line?.trim().to_string();
    (!line.is_empty() && line.len() <= 64 && line.bytes().all(|b| (0x20..0x7f).contains(&b)))
        .then_some(line)
}

/// Whether `program` loads a cached plugin given `flag` (the manifest's `[skills] flag` for the test plugin's id) and only then. The
/// scratch homes are made under `scratch` and removed after.
pub fn loads(program: &str, flag: &[String], scratch: &Path) -> bool {
    let with = listed(program, flag, &scratch.join("with"));
    let without = listed(program, &[], &scratch.join("without"));
    let _ = std::fs::remove_dir_all(scratch);
    with == Some(true) && without == Some(false)
}

/// The test plugin's id, for the flag the probe is given.
pub fn plugin_id() -> String {
    format!(
        "{}@{}",
        crate::shared_items::codex_plugin(PLUGIN_AGENT),
        crate::shared_items::CODEX_MARKETPLACE
    )
}

/// Whether `program`, started as `program <flag> app-server` in a scratch home holding the test plugin, lists its skill; `None` when it
/// could not be asked.
fn listed(program: &str, flag: &[String], home: &Path) -> Option<bool> {
    let _ = std::fs::remove_dir_all(home);
    let plugin = home
        .join("plugins")
        .join("cache")
        .join(crate::shared_items::CODEX_MARKETPLACE)
        .join(crate::shared_items::codex_plugin(PLUGIN_AGENT));
    let name = agora_core::brand::NAME;
    let skill = v1::SkillDef {
        description: format!("{name}'s check that this Codex loads its plugin"),
        files: vec![v1::SkillFile {
            path: "SKILL.md".into(),
            content: format!(
                "---\nname: {SKILL}\ndescription: {name}'s check that this Codex loads its plugin\n---\n"
            )
            .into_bytes(),
        }],
    };
    crate::shared_items::write_skills(
        &plugin,
        agora_adapters::manifest::SkillsLayout::CodexPluginCache,
        &[(SKILL.to_string(), skill)],
    )
    .ok()?;
    let mut cmd = command(program, Some(home));
    cmd.args(flag).arg("app-server");
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let lines = lines_of(&mut child);
    let answer = ask(&mut child, &lines, home);
    stop(child);
    answer.map(|r| lists_probe_skill(&r))
}

/// `initialize`, `initialized` and `skills/list` for `home`, in order; the answer to the last.
fn ask(
    child: &mut Child,
    lines: &mpsc::Receiver<String>,
    home: &Path,
) -> Option<serde_json::Value> {
    let mut stdin = child.stdin.take()?;
    let mut send = |v: serde_json::Value| writeln!(stdin, "{v}").and_then(|_| stdin.flush()).ok();
    let deadline = Instant::now() + WAIT;
    send(
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"clientInfo": {"name": "agora-probe", "version": "0"}, "capabilities": {}}}),
    )?;
    answer(lines, 1, deadline)?;
    send(serde_json::json!({"jsonrpc": "2.0", "method": "initialized"}))?;
    send(
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "skills/list",
        "params": {"cwds": [home.to_string_lossy()]}}),
    )?;
    answer(lines, 2, deadline)
}

/// The response with `id`, skipping notifications and anything that is not JSON, until `deadline`.
fn answer(lines: &mpsc::Receiver<String>, id: u64, deadline: Instant) -> Option<serde_json::Value> {
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        let line = lines.recv_timeout(left).ok()?;
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        if v.get("id").and_then(serde_json::Value::as_u64) == Some(id) {
            return Some(v);
        }
    }
}

/// Whether a `skills/list` answer names the test plugin's skill under the plugin's name and id.
pub fn lists_probe_skill(answer: &serde_json::Value) -> bool {
    let plugin = crate::shared_items::codex_plugin(PLUGIN_AGENT);
    let name = format!("{plugin}:{SKILL}");
    let id = plugin_id();
    answer
        .pointer("/result/data")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|d| d.get("skills").and_then(serde_json::Value::as_array))
        .flatten()
        .any(|s| {
            s.get("name").and_then(serde_json::Value::as_str) == Some(name.as_str())
                && s.get("pluginId").and_then(serde_json::Value::as_str) == Some(id.as_str())
        })
}

/// `program` with nothing of the node's environment but `PATH` (and what Windows needs to start a program), and, when given, `home` as
/// its home, Codex home and folder.
fn command(program: &str, home: Option<&Path>) -> Command {
    let path = std::env::var_os("PATH");
    let mut cmd = agora_platform::command(program, path.as_deref());
    cmd.env_clear().stderr(Stdio::null());
    if let Some(p) = path {
        cmd.env("PATH", p);
    }
    for k in SYSTEM_VARS {
        if let Some(v) = std::env::var_os(k) {
            cmd.env(k, v);
        }
    }
    if let Some(home) = home {
        cmd.env("HOME", home)
            .env("USERPROFILE", home)
            .env("CODEX_HOME", home)
            .current_dir(home);
    }
    cmd
}

/// The child's output lines, read on a thread of their own so a silent program never blocks the probe past its deadline.
fn lines_of(child: &mut Child) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
    }
    rx
}

fn stop(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skills_list_answer_counts_only_the_probe_plugins_own_skill() {
        let with = |name: &str, plugin: &str| {
            serde_json::json!({"id": 2, "result": {"data": [{"cwd": "/x", "skills": [
                {"name": "imagegen", "scope": "system"},
                {"name": name, "pluginId": plugin, "scope": "user"},
            ]}]}})
        };
        assert!(lists_probe_skill(&with(
            "shared-with-agents-probe:agora-probe",
            "shared-with-agents-probe@agora-shared"
        )));
        // A plain skill of the same name, another plugin, another marketplace: not the probe's.
        assert!(!lists_probe_skill(&with("agora-probe", "")));
        assert!(!lists_probe_skill(&with(
            "shared-with-agents-probe:agora-probe",
            "shared-with-agents-probe@other"
        )));
        assert!(!lists_probe_skill(&with(
            "other:agora-probe",
            "shared-with-agents-probe@agora-shared"
        )));
        assert!(!lists_probe_skill(
            &serde_json::json!({"id": 2, "error": {"code": -1}})
        ));
        assert_eq!(plugin_id(), "shared-with-agents-probe@agora-shared");
    }
}
