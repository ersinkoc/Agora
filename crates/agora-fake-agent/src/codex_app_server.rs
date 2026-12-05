//! A fake of what the node's Codex probe asks (ADR-0122 Amendment B decision 5): `--version`, and `app-server` speaking the few
//! JSON-RPC methods the probe sends (`initialize`, `initialized`, `skills/list`). Like codex-cli 0.174.0, it lists a cached plugin's
//! skills (`$CODEX_HOME/plugins/cache/<marketplace>/<plugin>/<version>/skills/<name>/`, named `<plugin.json name>:<name>`) only for a
//! plugin the arguments enable as `-c plugins={"<plugin>@<marketplace>"={enabled=true}}`. Started from a file whose name holds
//! `lists-all`, it lists every cached plugin's skills whatever the arguments say; with `lists-none`, none.

use std::io::{BufRead, Write};
use std::path::Path;

/// The version this fake says, as codex-cli says its own.
pub const VERSION: &str = "codex-cli 0.0.0-fake";

/// Whether `args` (without the program) ask for this mode: `--version`, or anything ending in `app-server`.
pub fn asked(args: &[String]) -> bool {
    matches!(args, [only] if only == "--version") || args.last().is_some_and(|a| a == "app-server")
}

/// Runs the mode for `args` (without the program); `program` is the file this process was started from.
pub fn run(program: &str, args: &[String]) -> std::io::Result<()> {
    let mut out = std::io::stdout();
    if matches!(args, [only] if only == "--version") {
        return writeln!(out, "{VERSION}");
    }
    let name = Path::new(program)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let enabled = enabled_plugins(args);
    let home = std::env::var_os("CODEX_HOME").map(std::path::PathBuf::from);
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let Some(id) = msg.get("id").cloned() else {
            continue;
        };
        let result = match msg.get("method").and_then(serde_json::Value::as_str) {
            Some("initialize") => serde_json::json!({"userAgent": VERSION}),
            Some("skills/list") => {
                let skills = home
                    .as_deref()
                    .map(|h| cached_skills(h, &name, &enabled))
                    .unwrap_or_default();
                serde_json::json!({"data": [{"cwd": "", "skills": skills, "errors": []}]})
            }
            _ => {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "unknown"}})
                )?;
                out.flush()?;
                continue;
            }
        };
        writeln!(
            out,
            "{}",
            serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result})
        )?;
        out.flush()?;
    }
    Ok(())
}

/// The plugin ids `-c plugins={"<id>"={enabled=true}, ...}` enables, read loosely: every quoted id followed by `={enabled=true}`.
fn enabled_plugins(args: &[String]) -> Vec<String> {
    let mut ids = Vec::new();
    for pair in args.windows(2) {
        let [flag, value] = pair else { continue };
        let Some(table) = (flag == "-c")
            .then(|| value.strip_prefix("plugins="))
            .flatten()
        else {
            continue;
        };
        for part in table.split('"').collect::<Vec<_>>().chunks(2) {
            if let [_, id] = part {
                if table.contains(&format!("\"{id}\"={{enabled=true}}")) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

/// The skills of the cached plugins this process loads, as codex's `skills/list` gives them.
fn cached_skills(home: &Path, program_name: &str, enabled: &[String]) -> Vec<serde_json::Value> {
    if program_name.contains("lists-none") {
        return Vec::new();
    }
    let every = program_name.contains("lists-all");
    let mut skills = Vec::new();
    let cache = home.join("plugins").join("cache");
    for market in read_names(&cache) {
        for plugin in read_names(&cache.join(&market)) {
            let id = format!("{plugin}@{market}");
            if !every && !enabled.contains(&id) {
                continue;
            }
            for version in read_names(&cache.join(&market).join(&plugin)) {
                let root = cache.join(&market).join(&plugin).join(&version);
                let Some(name) =
                    std::fs::read_to_string(root.join(".codex-plugin").join("plugin.json"))
                        .ok()
                        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                        .and_then(|v| v.get("name")?.as_str().map(str::to_string))
                else {
                    continue;
                };
                for skill in read_names(&root.join("skills")) {
                    skills.push(serde_json::json!({
                        "name": format!("{name}:{skill}"), "pluginId": id, "scope": "user",
                    }));
                }
            }
        }
    }
    skills
}

fn read_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
