//! Giving an agent its own mesh MCP server at launch (docs/specs/agent-manifest.md `[mcp]`, ADR-0008). Pure: turns the
//! manifest's `[mcp]` section plus what the node serves into a plan (files to write, arguments to append, variables to
//! set). The supervisor carries the plan out. Agents are data, not code: how a given agent wants its MCP server
//! described is in its manifest, not here.
//!
//! Placeholders usable in `path`, `flag` and `env` values: `{worktree}`, `{socket}` (this agent's mesh socket),
//! `{mcp_command}` (the program that serves it) and `{config_file}` (the file written for `config_file`/`cli_flag`). The
//! `_toml` forms, `{socket_toml}` and `{mcp_command_toml}`, are the same values as quoted TOML strings, for agents that take
//! config overrides as `key=value` flags (Codex's `-c mcp_servers.NAME.command=...`).
//!
//! Safety (threat T6, a third-party manifest): files are only ever written **inside the agent's worktree**. A path
//! that is absolute outside it, or that climbs out with `..`, is refused, so a manifest cannot make the node write
//! into the user's home or config directories.

use std::fmt::{self, Write as _};

use agora_platform::{HookShell, StatusLineShell};
use std::path::{Component, Path, PathBuf};

use serde_json::json;

use crate::manifest::{McpMethod, McpSpec};

/// What the node serves for this agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The program an MCP client runs to talk to the endpoint (`agora`).
    pub command: PathBuf,
    /// The agent's own socket.
    pub socket: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    /// `(path inside the worktree, contents)`.
    pub files: Vec<(PathBuf, String)>,
    pub argv_extra: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InjectError {
    /// A placeholder this module does not know.
    UnknownPlaceholder(String),
    /// A path that would leave the worktree.
    OutsideWorktree(String),
    /// The spec needs something it does not have (checked at manifest load; this is the second line of defence).
    Incomplete,
}

impl fmt::Display for InjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPlaceholder(p) => write!(f, "unknown placeholder {{{p}}}"),
            Self::OutsideWorktree(p) => write!(f, "{p} is outside the worktree"),
            Self::Incomplete => write!(f, "incomplete [mcp] section"),
        }
    }
}

impl std::error::Error for InjectError {}

fn expand(template: &str, vars: &[(&str, String)]) -> Result<String, InjectError> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            // A lone brace is literal text.
            out.push_str(&rest[open..]);
            return Ok(out);
        };
        let name = &after[..close];
        match vars.iter().find(|(k, _)| *k == name) {
            Some((_, v)) => out.push_str(v),
            None => return Err(InjectError::UnknownPlaceholder(name.to_string())),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// `path` resolved against the worktree, refusing anything that ends up outside it.
fn inside(worktree: &Path, path: &str) -> Result<PathBuf, InjectError> {
    let p = Path::new(path);
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        worktree.join(p)
    };
    // Lexical check: no `..` anywhere (a path that merely contains one is refused even if it would come back).
    if full.components().any(|c| matches!(c, Component::ParentDir)) || !full.starts_with(worktree) {
        return Err(InjectError::OutsideWorktree(path.to_string()));
    }
    Ok(full)
}

/// The node's own mesh server as an `mcpServers` entry: the one place it is made, for the worktree file and the one file of ADR-0122
/// Amendment C alike, so the two never differ.
fn mesh_entry(ep: &Endpoint) -> serde_json::Value {
    json!({
        "command": ep.command.to_string_lossy(),
        "args": ["mesh", "stdio", "--socket", ep.socket.to_string_lossy()],
    })
}

/// The JSON most MCP-capable agents read: `{ "mcpServers": { name: { command, args } } }`.
fn json_config(ep: &Endpoint) -> String {
    let mut map = serde_json::Map::new();
    map.insert(MESH_SERVER.to_string(), mesh_entry(ep));
    let cfg = json!({ "mcpServers": map });
    // Pretty: people read these files to see what the node did.
    serde_json::to_string_pretty(&cfg).unwrap_or_default()
}

/// The name of the node's own mesh server in an agent's MCP configuration. A shared server never takes it (ADR-0122 Amendment C:
/// the node refuses such an item with `reserved_name`, and every writer here leaves it out as a second line of defence).
pub const MESH_SERVER: &str = "agora-mesh";

/// ADR-0122 decision 5: the arguments that give a kind that takes MCP servers as flags (`[mcp] server_flag`, `server_url_flag`) each
/// shared server, in the order given: a program with `server_flag`, a server at a URL with `server_url_flag` (left out when the kind
/// has none). The values are TOML (strings quoted, `args` an array, `env` and `headers` inline tables with quoted keys). A server
/// that would replace the node's own mesh server, or whose name is not a plain `a-z0-9-` word (it becomes part of a config key), is
/// left out, as from the file.
pub fn server_args(spec: &McpSpec, servers: &[SharedServer]) -> Result<Vec<String>, InjectError> {
    let table = |pairs: &[(String, String)]| {
        let inner: Vec<String> = pairs
            .iter()
            .map(|(k, v)| format!("{} = {}", toml_string(k), toml_string(v)))
            .collect();
        if inner.is_empty() {
            "{}".to_string()
        } else {
            format!("{{ {} }}", inner.join(", "))
        }
    };
    let mut out = Vec::new();
    for s in servers {
        let plain = !s.name.is_empty()
            && s.name.len() <= 64
            && s.name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !plain || s.name == MESH_SERVER {
            continue;
        }
        let (template, vars): (&[String], Vec<(&str, String)>) = if s.url.is_empty() {
            let args: Vec<String> = s.args.iter().map(|a| toml_string(a)).collect();
            (
                &spec.server_flag,
                vec![
                    ("server_name", s.name.clone()),
                    ("server_command_toml", toml_string(&s.command)),
                    ("server_args_toml", format!("[{}]", args.join(", "))),
                    ("server_env_toml", table(&s.env)),
                ],
            )
        } else {
            (
                &spec.server_url_flag,
                vec![
                    ("server_name", s.name.clone()),
                    ("server_url_toml", toml_string(&s.url)),
                    ("server_headers_toml", table(&s.headers)),
                ],
            )
        };
        for a in template {
            out.push(expand(a, &vars)?);
        }
    }
    Ok(out)
}

/// The shared servers a file written by [`shared_json`] holds, in name order: the node's own record of what an agent was given, read
/// again at a restart (after the revoked ones were taken out) to give a kind that takes flags the same servers. Anything that is not
/// such an entry is left out.
pub fn servers_from_json(text: &str) -> Vec<SharedServer> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(map) = v.get("mcpServers").and_then(|m| m.as_object()) else {
        return Vec::new();
    };
    let strings = |o: Option<&serde_json::Value>| -> Option<Vec<(String, String)>> {
        match o {
            None => Some(Vec::new()),
            Some(v) => v
                .as_object()?
                .iter()
                .map(|(k, x)| Some((k.clone(), x.as_str()?.to_string())))
                .collect(),
        }
    };
    let mut out = Vec::new();
    for (name, e) in map {
        let entry = if let Some(url) = e.get("url").and_then(|u| u.as_str()) {
            strings(e.get("headers")).map(|headers| SharedServer {
                name: name.clone(),
                command: String::new(),
                args: Vec::new(),
                env: Vec::new(),
                url: url.to_string(),
                headers,
            })
        } else {
            let command = e.get("command").and_then(|c| c.as_str());
            // Every argument a string, or the entry is not one (an argument left out would change what runs).
            let args: Option<Vec<String>> = e
                .get("args")
                .and_then(|a| a.as_array())
                .and_then(|a| a.iter().map(|x| x.as_str().map(str::to_string)).collect());
            match (command, args, strings(e.get("env"))) {
                (Some(command), Some(args), Some(env)) => Some(SharedServer {
                    name: name.clone(),
                    command: command.to_string(),
                    args,
                    env,
                    url: String::new(),
                    headers: Vec::new(),
                }),
                _ => None,
            }
        };
        out.extend(entry);
    }
    out
}

/// ADR-0122: one shared MCP server as the node gives it to an agent, its secrets already filled from the node's own store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedServer {
    pub name: String,
    /// A program (`command`, `args`, `env`) or a remote server (`url`, `headers`).
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub url: String,
    pub headers: Vec<(String, String)>,
}

/// The JSON file of the shared MCP servers (`{ "mcpServers": { name: ... } }`): a program as `command`, `args`, `env`; a remote server
/// as `type: "http"`, `url`, `headers`. A name that would replace the node's own mesh server is left out.
pub fn shared_json(servers: &[SharedServer]) -> String {
    serde_json::to_string_pretty(&json!({ "mcpServers": shared_map(servers) })).unwrap_or_default()
}

/// ADR-0122 Amendment C: the one file of a kind that takes one MCP file (`[mcp] shared_in_config`): the node's own mesh server, made
/// by the same code as the worktree file's, and the shared servers as [`shared_json`] writes them. The mesh server is put in last, so
/// no shared entry can stand in its place even if one named like it got this far.
pub fn config_json(ep: &Endpoint, servers: &[SharedServer]) -> String {
    let mut map = shared_map(servers);
    map.insert(MESH_SERVER.to_string(), mesh_entry(ep));
    serde_json::to_string_pretty(&json!({ "mcpServers": map })).unwrap_or_default()
}

/// ADR-0122 Amendment C: the arguments of `[mcp] flag` with `{config_file}` naming `file` (the one file outside the worktree) instead
/// of the worktree file; the other placeholders as [`plan`] fills them.
pub fn config_file_args(
    spec: &McpSpec,
    worktree: &Path,
    ep: &Endpoint,
    file: &Path,
) -> Result<Vec<String>, InjectError> {
    if spec.flag.is_empty() {
        return Err(InjectError::Incomplete);
    }
    let mut vars = vars_for(worktree, ep);
    vars.push(("config_file", file.to_string_lossy().into_owned()));
    spec.flag.iter().map(|a| expand(a, &vars)).collect()
}

fn shared_map(servers: &[SharedServer]) -> serde_json::Map<String, serde_json::Value> {
    let mut map = serde_json::Map::new();
    for s in servers.iter().filter(|s| s.name != MESH_SERVER) {
        let pairs = |v: &[(String, String)]| -> serde_json::Map<String, serde_json::Value> {
            v.iter().map(|(k, x)| (k.clone(), json!(x))).collect()
        };
        let entry = if s.url.is_empty() {
            json!({"command": s.command, "args": s.args, "env": pairs(&s.env)})
        } else {
            json!({"type": "http", "url": s.url, "headers": pairs(&s.headers)})
        };
        map.insert(s.name.clone(), entry);
    }
    map
}

/// The arguments that give an agent the shared servers' file (`[mcp] shared_flag` with `{shared_config_file}`); empty when the kind
/// declares none.
pub fn shared_args(spec: &McpSpec, file: &Path) -> Result<Vec<String>, InjectError> {
    let vars = [("shared_config_file", file.to_string_lossy().into_owned())];
    spec.shared_flag.iter().map(|a| expand(a, &vars)).collect()
}

/// ADR-0122: the arguments that give an agent the folder of its shared skills (`[skills] flag` with `{skills_dir}`).
pub fn skills_args(
    spec: &crate::manifest::SkillsSpec,
    dir: &Path,
) -> Result<Vec<String>, InjectError> {
    let vars = [("skills_dir", dir.to_string_lossy().into_owned())];
    spec.flag.iter().map(|a| expand(a, &vars)).collect()
}

/// ADR-0122 Amendment B: the arguments that enable an agent's own plugin in the tool's plugin cache (`[skills] flag` with
/// `{plugin_id}`, `layout = "codex_plugin_cache"`). Only that placeholder is replaced, so the flag may hold the braces of an inline TOML
/// table. The id is the node's own (`<plugin>@<marketplace>`, of `a-z0-9`, `-`, `_`, `.` and one `@`), so it can never close the table.
pub fn plugin_args(
    spec: &crate::manifest::SkillsSpec,
    plugin_id: &str,
) -> Result<Vec<String>, InjectError> {
    let ok = !plugin_id.is_empty()
        && plugin_id.len() <= 128
        && plugin_id.split_once('@').is_some_and(|(plugin, market)| {
            !plugin.is_empty() && !market.is_empty() && !market.contains('@')
        })
        && plugin_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.@".contains(&b));
    if !ok {
        return Err(InjectError::Incomplete);
    }
    Ok(spec
        .flag
        .iter()
        .map(|a| a.replace("{plugin_id}", plugin_id))
        .collect())
}

/// ADR-0122 (M8.4): the variable that gives an adapter agent the folder of its shared skills (`[skills] env`), when its kind names one:
/// the folder, or the folder below it the variable names (`SKILLS_ENV`, t-4539: WrongStack's `skills/`). `None` for a kind on the flag
/// route, and for a folder whose path is not text (a variable set to a mangled path would name another).
pub fn skills_env(spec: &crate::manifest::SkillsSpec, dir: &Path) -> Option<(String, String)> {
    let var = spec.env.clone()?;
    let below = crate::manifest::SKILLS_ENV
        .iter()
        .find(|e| e.var == var)
        .map_or("", |e| e.below);
    let named = if below.is_empty() {
        dir.to_path_buf()
    } else {
        dir.join(below)
    };
    Some((var, named.to_str()?.to_string()))
}

/// ADR-0118 decision 8: the arguments that give an agent its hooks file (`[hooks] flag` with `{hooks_file}`).
pub fn hooks_args(
    spec: &crate::manifest::HooksSpec,
    file: &Path,
) -> Result<Vec<String>, InjectError> {
    let vars = [("hooks_file", file.to_string_lossy().into_owned())];
    spec.flag.iter().map(|a| expand(a, &vars)).collect()
}

/// A word quoted for PowerShell: inside `'…'`, every character PowerShell takes as a single quote doubled. That is U+0027 and the
/// typographic U+2018..U+201B (about_Quoting_Rules); one left single ends the string there, so a path holding `’` (a Windows user
/// name like "O’Connor", in the program's path under the profile) would end the word early (F2454). A doubled one is read as one
/// literal of that character.
fn ps_quote(w: &str) -> String {
    let mut out = String::with_capacity(w.len() + 2);
    out.push('\'');
    for c in w.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// A word quoted for a POSIX shell.
fn sh_quote(w: &str) -> String {
    format!("'{}'", w.replace('\'', "'\\''"))
}

/// ADR-0091 step 4: the arguments that give a tool its settings file (`[status_line] flag` with `{settings_file}`).
pub fn status_line_args(
    spec: &crate::manifest::StatusLineSpec,
    file: &Path,
) -> Result<Vec<String>, InjectError> {
    let vars = [("settings_file", file.to_string_lossy().into_owned())];
    spec.flag.iter().map(|a| expand(a, &vars)).collect()
}

/// ADR-0118 decision 9: the hooks file of `format = "claude_settings_json"`: for each `[[hooks.event]]`, a command hook (5 s) that runs
/// `<agora> agent report --state STATE --event NAME [--session-from PATH]`, every word quoted for a POSIX shell. The command prints
/// nothing and always exits 0, so a hook can never block or allow a tool. Events of one name are kept in the manifest's order.
pub fn claude_settings_json(spec: &crate::manifest::HooksSpec, agora: &Path) -> String {
    claude_settings(Some((spec, HookShell::Posix)), None, agora)
}

/// The longest status line command of the person's own that is chained (bytes).
pub const MAX_OWN_STATUS_COMMAND: usize = 8192;

/// ADR-0091 step 4: the status line the person set in their own user-level settings, which the reporter runs after it reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnStatusLine {
    pub command: String,
    pub padding: Option<u64>,
    pub refresh_interval: Option<u64>,
}

/// The person's own status line in the text of their settings file: `statusLine` of `type` `command` with a command of at most
/// [`MAX_OWN_STATUS_COMMAND`] bytes and no NUL; its `padding` and `refreshInterval` only when they are whole numbers. Anything else
/// (no such key, another type, a file that is not JSON) is `None`: the reporter then shows nothing of its own.
pub fn own_status_line(settings: &str) -> Option<OwnStatusLine> {
    let v: serde_json::Value = serde_json::from_str(settings).ok()?;
    let line = v.get("statusLine")?;
    if line.get("type").and_then(|t| t.as_str()) != Some("command") {
        return None;
    }
    let command = line.get("command")?.as_str()?;
    if command.trim().is_empty() || command.len() > MAX_OWN_STATUS_COMMAND || command.contains('\0')
    {
        return None;
    }
    // A line that already runs the reporter (copied from a settings file the node wrote) is not chained to itself: the reporter's two
    // words, each a word of its own, as the node writes them in any shell. A person's own command that merely holds those letters
    // inside its words (`my-agent statusline.sh`) is theirs.
    let words: Vec<&str> = command.split_whitespace().collect();
    if words
        .windows(2)
        .any(|w| w[0] == "agent" && w[1] == "statusline")
    {
        return None;
    }
    let small = |k: &str| line.get(k).and_then(|n| n.as_u64()).filter(|n| *n <= 3600);
    Some(OwnStatusLine {
        command: command.to_string(),
        padding: small("padding"),
        refresh_interval: small("refreshInterval"),
    })
}

/// ADR-0091 step 4: the status line command: `<agora> agent statusline --window MINUTES:PERCENT:RESETS ... [--chain COMMAND]`, every
/// word quoted for the shell the tool runs it in (`shell`): a POSIX shell, Git Bash (the same quoting, paths written with `/` and
/// without `\\?\`) or PowerShell (single quotes, started with `&`, its exit code kept). The paths are the manifest's checked dotted
/// words. On Windows (t-823) the person's own command goes as `--chain-hex` with `--chain-shell`, so neither shell reads its quoting on
/// the way, and the reporter runs it in the same kind of shell the tool would have.
pub fn status_line_command(
    spec: &crate::manifest::StatusLineSpec,
    agora: &Path,
    own: Option<&OwnStatusLine>,
    shell: &StatusLineShell,
) -> String {
    let path = |p: &Path| {
        if matches!(shell, StatusLineShell::Posix) {
            return p.to_string_lossy().into_owned();
        }
        git_bash_path(p)
    };
    let quote = |word: &str| {
        if matches!(shell, StatusLineShell::PowerShell(_)) {
            ps_quote(word)
        } else {
            sh_quote(word)
        }
    };
    let mut words = vec![quote(&path(agora)), "agent".into(), "statusline".into()];
    for w in &spec.window {
        words.push("--window".into());
        words.push(quote(&format!("{}:{}:{}", w.minutes, w.percent, w.resets)));
    }
    if let Some(own) = own {
        match shell {
            StatusLineShell::Posix => {
                words.push("--chain".into());
                words.push(sh_quote(&own.command));
            }
            StatusLineShell::GitBash(exe) | StatusLineShell::PowerShell(exe) => {
                let mut encoded = String::with_capacity(own.command.len() * 2);
                for byte in own.command.bytes() {
                    let _ = write!(encoded, "{byte:02x}");
                }
                words.extend([
                    "--chain-hex".into(),
                    encoded,
                    "--chain-shell".into(),
                    if matches!(shell, StatusLineShell::PowerShell(_)) {
                        "powershell".into()
                    } else {
                        "bash".into()
                    },
                    quote(&path(exe)),
                ]);
            }
        }
    }
    let command = words.join(" ");
    if matches!(shell, StatusLineShell::PowerShell(_)) {
        format!("& {command}; exit $LASTEXITCODE")
    } else {
        command
    }
}

/// A Windows path as Git Bash and PowerShell both take it: `/` for `\`, without the `\\?\` prefix (a `\\?\UNC\` share as `//share`).
fn git_bash_path(p: &Path) -> String {
    let path = p.to_string_lossy().replace('\\', "/");
    if let Some(unc) = path.strip_prefix("//?/UNC/") {
        return format!("//{unc}");
    }
    path.strip_prefix("//?/").unwrap_or(&path).to_string()
}

/// The settings file of `format = "claude_settings_json"`: `hooks` (ADR-0118) and `statusLine` (ADR-0091 step 4), each when given, and
/// nothing else, so the file can change no permission, environment or other setting of the tool ([`with_unasked`] adds the one permission
/// the machine's person may choose). The hooks' commands are quoted for the
/// shell given with them. A native PowerShell entry also selects that shell explicitly (t-6723).
pub fn claude_settings(
    hooks: Option<(&crate::manifest::HooksSpec, HookShell)>,
    status: Option<(
        &crate::manifest::StatusLineSpec,
        Option<&OwnStatusLine>,
        &StatusLineShell,
    )>,
    agora: &Path,
) -> String {
    claude_settings_asking(hooks, status, agora, None)
}

/// ADR-0200 layer 1: [`claude_settings`] for a run whose permission prompt is brought to the window. With `ask_binding` (the binding
/// the node minted for this launch, [`ask_binding_word`]) and a kind whose manifest has a `permission` event
/// ([`crate::manifest::HooksSpec::permission_ask`]), that event's entry runs `<agora> agent ask --hook BINDING --event NAME
/// [--session-from PATH]` in place of its report (the command reports `blocked` itself first), with the hook's `timeout` its
/// `ask_max_s` and 10 s more, so the node, not the tool, ends the wait. Its words go through the same quoting as every report entry's,
/// for the same shell. Every other entry, and every entry of the same event that does not ask, is written as [`claude_settings`]
/// writes it, in the same order. Without a binding, a binding that is not a plain word, or an event or session path the command would
/// not take, no entry asks: the report stays, and the tool's own dialog decides as before.
pub fn claude_settings_asking(
    hooks: Option<(&crate::manifest::HooksSpec, HookShell)>,
    status: Option<(
        &crate::manifest::StatusLineSpec,
        Option<&OwnStatusLine>,
        &StatusLineShell,
    )>,
    agora: &Path,
    ask_binding: Option<&str>,
) -> String {
    settings_text(hooks, status, agora, ask_binding, false)
}

/// t-19338: [`claude_settings_asking`] for a tool on Windows that starts a hook's program itself (`command` and `args`, no shell): the
/// reports that run again and again in a turn are written so, which saves a shell's start before and after each tool call. Three keep
/// the shell line of `hooks`: `SessionStart`, whose report may switch the session and is known by that line (ADR-0118 Amendment C),
/// the permission prompt's ask, and the stand in the background.
pub fn claude_settings_direct(
    hooks: (&crate::manifest::HooksSpec, HookShell),
    status: Option<(
        &crate::manifest::StatusLineSpec,
        Option<&OwnStatusLine>,
        &StatusLineShell,
    )>,
    agora: &Path,
    ask_binding: Option<&str>,
) -> String {
    settings_text(Some(hooks), status, agora, ask_binding, true)
}

fn settings_text(
    hooks: Option<(&crate::manifest::HooksSpec, HookShell)>,
    status: Option<(
        &crate::manifest::StatusLineSpec,
        Option<&OwnStatusLine>,
        &StatusLineShell,
    )>,
    agora: &Path,
    ask_binding: Option<&str>,
    direct: bool,
) -> String {
    let mut top = serde_json::Map::new();
    if let Some((spec, shell)) = hooks {
        top.insert(
            "hooks".into(),
            hooks_value(spec, agora, shell, ask_binding, direct),
        );
        // t-6321: the manifest's fixed settings for the run (checked: plain names, never `hooks` or `statusLine`).
        for (name, on) in &spec.settings {
            top.insert(name.clone(), json!(*on));
        }
    }
    if let Some((spec, own, shell)) = status {
        let mut line = serde_json::Map::new();
        line.insert("type".into(), json!("command"));
        line.insert(
            "command".into(),
            json!(status_line_command(spec, agora, own, shell)),
        );
        if let Some(p) = own.and_then(|o| o.padding) {
            line.insert("padding".into(), json!(p));
        }
        if let Some(r) = own.and_then(|o| o.refresh_interval) {
            line.insert("refreshInterval".into(), json!(r));
        }
        top.insert("statusLine".into(), serde_json::Value::Object(line));
    }
    serde_json::to_string_pretty(&serde_json::Value::Object(top)).unwrap_or_default()
}

/// ADR-0213: the tools of the mesh server an agent may use without its tool asking, where the machine's person chose so: reading what
/// the others wrote and are, and sending messages. Never a start, a screen, an approval, a hand-over, a card or a lease. The list is
/// here and not in a manifest, so a manifest cannot make it longer; a new tool is not in it until ADR-0213 is changed.
pub const MESSAGE_TOOLS: [&str; 10] = [
    "inbox",
    "inbox_wait",
    "agents_list",
    "workspace_status",
    "machines_list",
    "task_list",
    "team_status",
    "project_notices",
    "send_message",
    "ask",
];

/// ADR-0213: `settings` (as [`claude_settings_asking`] wrote it) with one rule for each of [`MESSAGE_TOOLS`], spelled as the kind's
/// `[mcp] unasked_rule` says. Text that is no JSON object is given back as it is.
pub fn with_unasked(settings: &str, rule: &str) -> String {
    let Ok(serde_json::Value::Object(mut top)) = serde_json::from_str(settings) else {
        return settings.to_string();
    };
    let allow: Vec<String> = MESSAGE_TOOLS
        .iter()
        .map(|tool| rule.replace("{tool}", tool))
        .collect();
    top.insert("permissions".into(), json!({ "allow": allow }));
    serde_json::to_string_pretty(&serde_json::Value::Object(top))
        .unwrap_or_else(|_| settings.to_string())
}

/// ADR-0118 decision 9: the report command one `[[hooks.event]]` runs, every word quoted for the shell the tool runs it in. It holds no
/// socket, token or agent id (those come from the environment), so it is the same for every agent of a kind. In PowerShell (ADR-0118
/// step 5, t-2569) the node's program is started with `&`, every word in single quotes with each quote doubled (the curly ones too). In
/// Git Bash (t-5183) the words are quoted as for any POSIX shell and the program's path is written with `/`. In both the path has no
/// `\\?\` prefix, so the words are the same however the node found its own path.
fn hook_command_in(
    spec: &crate::manifest::HooksSpec,
    e: &crate::manifest::HookEvent,
    agora: &Path,
    shell: HookShell,
) -> String {
    hook_words(spec, e, agora, shell, Run::Report(Stand::No))
}

/// The longest binding an ask entry carries (the node mints 32 hex digits; `agora agent ask` takes at most this many).
pub const MAX_ASK_BINDING: usize = 64;

/// ADR-0200 layer 1: whether `binding` is one an ask entry may carry: ASCII letters and digits, at most [`MAX_ASK_BINDING`], exactly
/// what `agora agent ask --hook` takes.
pub fn ask_binding_word(binding: &str) -> bool {
    !binding.is_empty()
        && binding.len() <= MAX_ASK_BINDING
        && binding.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// ADR-0200 layer 1 (t-12359): the ask binding written into a `claude_settings_asking` document, when it has an ask entry. Read by a
/// node taking up a process that already read its hooks file at launch, so the running process keeps the binding it holds. Only a word
/// [`ask_binding_word`] accepts is returned; anything else is ignored.
pub fn ask_binding_in_settings(text: &str) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(text).ok()?;
    let list = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_array()).cloned();
    // An entry of another shape says nothing about the ones after it.
    let commands = doc
        .get("hooks")?
        .as_object()?
        .values()
        .flat_map(|entries| list(Some(entries)).unwrap_or_default())
        .flat_map(|entry| list(entry.get("hooks")).unwrap_or_default());
    for hook in commands {
        let Some(command) = hook.get("command").and_then(|c| c.as_str()) else {
            continue;
        };
        let mut words = command.split_whitespace();
        if words.any(|w| w == "--hook") {
            let binding = words.next().unwrap_or("").trim_matches(['\'', '"']);
            if ask_binding_word(binding) {
                return Some(binding.to_string());
            }
        }
    }
    None
}

/// ADR-0200 layer 1: the binding and the hook's `timeout` (seconds) of `e`'s ask entry, when `e` is the kind's `permission` event and
/// its words are ones `agora agent ask` takes (the event a word of `A-Za-z0-9_`, the session path one of `A-Za-z0-9_.`, both checked at
/// the manifest's load too); `None` writes the report entry instead.
fn ask_entry<'a>(
    spec: &crate::manifest::HooksSpec,
    e: &crate::manifest::HookEvent,
    binding: Option<&'a str>,
) -> Option<(&'a str, u64)> {
    let binding = binding.filter(|b| ask_binding_word(b))?;
    let (event, secs) = spec.permission_ask()?;
    let word = |w: &str, extra: &[u8]| {
        !w.is_empty()
            && w.len() <= crate::manifest::MAX_HOOK_TEXT
            && w.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || extra.contains(&b))
    };
    let plain = word(&e.name, b"") && spec.session.as_deref().is_none_or(|s| word(s, b"."));
    (std::ptr::eq(event, e) && e.ask == Some(crate::manifest::HookAsk::Permission) && plain)
        .then_some((binding, secs.saturating_add(ASK_TIMEOUT_MARGIN_S)))
}

/// ADR-0200 layer 1: how much longer than the card's own time (`ask_max_s`) the tool lets an ask entry run, so the node's end of the
/// question, not the tool's, is what ends the wait.
pub const ASK_TIMEOUT_MARGIN_S: u64 = 10;

/// What one entry's command runs: the report (with a stand, t-6331), or ADR-0200's ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run<'a> {
    Report(Stand),
    /// `agent ask --hook BINDING` in place of `agent report --state STATE`.
    Ask(&'a str),
}

/// t-6331: whether a report command stands by in its `Stop` hook, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stand {
    No,
    /// The report, then the stand (`--stand N` after the report's words).
    AfterReport(u64),
    /// The stand alone, no state (`--state` left out).
    Only(u64),
}

/// [`hook_command_in`]'s words, with a stand (t-6331), or an ask's (ADR-0200 layer 1): every word through the one `quote` of the shell.
fn hook_words(
    spec: &crate::manifest::HooksSpec,
    e: &crate::manifest::HookEvent,
    agora: &Path,
    shell: HookShell,
    run: Run<'_>,
) -> String {
    let quote = |w: &str| match shell {
        HookShell::Posix | HookShell::GitBash => sh_quote(w),
        HookShell::PowerShell => ps_quote(w),
    };
    let program = match shell {
        HookShell::Posix => quote(&agora.to_string_lossy()),
        HookShell::GitBash => quote(&git_bash_path(agora)),
        HookShell::PowerShell => format!("& {}", quote(&plain_windows_path(agora))),
    };
    std::iter::once(program)
        .chain(hook_args(spec, e, run).into_iter().map(|w| match w {
            Word::Ours(w) => w,
            Word::Given(w) => quote(&w),
        }))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The program's path as Windows programs take it, without the `\\?\` prefix.
fn plain_windows_path(p: &Path) -> String {
    let path = p.to_string_lossy();
    match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(&path).to_string(),
    }
}

/// One word after the program: one written here, which no shell reads otherwise, or one given (the manifest's, the binding), quoted.
enum Word {
    Ours(String),
    Given(String),
}

/// The words after the program in a hook's command, the same for a shell line ([`hook_words`]) and for `args` (t-19338).
fn hook_args(
    spec: &crate::manifest::HooksSpec,
    e: &crate::manifest::HookEvent,
    run: Run<'_>,
) -> Vec<Word> {
    let ours = |w: &str| Word::Ours(w.to_string());
    let state = match e.state {
        crate::manifest::HookState::Working => "working",
        crate::manifest::HookState::Blocked => "blocked",
        crate::manifest::HookState::Idle => "idle",
        crate::manifest::HookState::Done => "done",
    };
    let mut words = vec![ours("agent")];
    match run {
        Run::Ask(binding) => {
            words.extend([ours("ask"), ours("--hook"), Word::Given(binding.into())]);
        }
        Run::Report(stand) => {
            words.push(ours("report"));
            if !matches!(stand, Stand::Only(_)) {
                words.extend([ours("--state"), ours(state)]);
            }
        }
    }
    words.extend([ours("--event"), Word::Given(e.name.clone())]);
    if let Some(path) = &spec.session {
        words.extend([ours("--session-from"), Word::Given(path.clone())]);
    }
    if let Run::Report(Stand::AfterReport(secs) | Stand::Only(secs)) = run {
        words.extend([ours("--stand"), Word::Ours(secs.to_string())]);
    }
    words
}

/// t-6331: the event entry that ends a turn (`mail = "stop"`) of a kind that stands by `route`'s way, with its seconds.
fn stands_at(
    spec: &crate::manifest::HooksSpec,
    e: &crate::manifest::HookEvent,
    route: crate::manifest::HookStand,
) -> Option<u64> {
    spec.stand_route()
        .filter(|(r, _)| *r == route)
        .filter(|_| e.mail == Some(crate::manifest::HookMail::Stop))
        .map(|(_, secs)| secs)
}

/// The manifest's events grouped by name, in the order each name first appears; events of one name keep the manifest's order.
fn events_by_name(
    spec: &crate::manifest::HooksSpec,
) -> Vec<(&str, Vec<&crate::manifest::HookEvent>)> {
    let mut events: Vec<(&str, Vec<&crate::manifest::HookEvent>)> = Vec::new();
    for e in &spec.event {
        match events.iter_mut().find(|(n, _)| *n == e.name) {
            Some((_, list)) => list.push(e),
            None => events.push((e.name.as_str(), vec![e])),
        }
    }
    events
}

fn hooks_value(
    spec: &crate::manifest::HooksSpec,
    agora: &Path,
    shell: HookShell,
    ask_binding: Option<&str>,
    direct: bool,
) -> serde_json::Value {
    let program = plain_windows_path(agora);
    // The tool puts its own values in place of `${…}` in a direct hook's words.
    let direct = direct && !program.contains("${");
    let hooks: serde_json::Map<String, serde_json::Value> = events_by_name(spec)
        .into_iter()
        .map(|(name, list)| {
            let entry = |e: &crate::manifest::HookEvent, mut hook: serde_json::Value| {
                if shell == HookShell::PowerShell {
                    hook["shell"] = json!("powershell");
                }
                let mut entry = serde_json::Map::new();
                if let Some(m) = &e.matcher {
                    entry.insert("matcher".into(), json!(m));
                }
                entry.insert("hooks".into(), json!([hook]));
                serde_json::Value::Object(entry)
            };
            // t-6331: the stand runs beside the turn's own report, in the background, and wakes the agent for an item.
            let stand = list.iter().find_map(|e| {
                stands_at(spec, e, crate::manifest::HookStand::AsyncRewake).map(|secs| {
                    let command = hook_words(spec, e, agora, shell, Run::Report(Stand::Only(secs)));
                    entry(
                        e,
                        json!({"type": "command", "command": command, "timeout": secs, "async": true, "asyncRewake": true}),
                    )
                })
            });
            let list = list
                .into_iter()
                .map(|e| {
                    // ADR-0200 layer 1: the permission event's entry asks, in place of its report.
                    if let Some((binding, timeout)) = ask_entry(spec, e, ask_binding) {
                        let command = hook_words(spec, e, agora, shell, Run::Ask(binding));
                        return entry(e, json!({"type": "command", "command": command, "timeout": timeout}));
                    }
                    if direct && e.name != "SessionStart" {
                        let args: Vec<String> = hook_args(spec, e, Run::Report(Stand::No))
                            .into_iter()
                            .map(|(Word::Ours(w) | Word::Given(w))| w)
                            .collect();
                        let mut entry = serde_json::Map::new();
                        if let Some(m) = &e.matcher {
                            entry.insert("matcher".into(), json!(m));
                        }
                        let hook = json!({"type": "command", "command": program, "args": args, "timeout": 5});
                        entry.insert("hooks".into(), json!([hook]));
                        return serde_json::Value::Object(entry);
                    }
                    let command = hook_command_in(spec, e, agora, shell);
                    // A Claude SessionStart reporter must be a direct child to switch the session.
                    let command = if e.name == "SessionStart" && matches!(shell, HookShell::Posix | HookShell::GitBash) {
                        format!("exec {command}")
                    } else {
                        command
                    };
                    entry(e, json!({"type": "command", "command": command, "timeout": 5}))
                })
                .chain(stand)
                .collect();
            (name.to_string(), serde_json::Value::Array(list))
        })
        .collect();
    serde_json::Value::Object(hooks)
}

/// ADR-0118 step 4 (t-2321): the hooks of `format = "codex_config_flags"`, given as `-c hooks.<Event>=[…]` arguments and no file
/// (checked on codex-cli 0.172.0 and 0.174.0: `matcher` and `command` are strings, `timeout` is whole seconds). Each runs the same
/// report command as [`claude_settings_json`]'s, so the arguments are the same for every agent: Codex asks the person to review them
/// once per machine, and again only when the node's program path changes.
pub fn codex_config_flags(spec: &crate::manifest::HooksSpec, agora: &Path) -> Vec<String> {
    codex_config_flags_for(spec, agora, HookShell::Posix)
}

/// [`codex_config_flags`] with each command quoted for the shell the tool runs it in here ([`agora_platform::hook_shell`]): on Windows
/// Codex runs its hooks in PowerShell (ADR-0118 step 5, t-2569). [`HookShell::Posix`] gives exactly [`codex_config_flags`]'s arguments.
pub fn codex_config_flags_for(
    spec: &crate::manifest::HooksSpec,
    agora: &Path,
    shell: HookShell,
) -> Vec<String> {
    events_by_name(spec)
        .into_iter()
        .flat_map(|(name, list)| {
            let groups: Vec<String> = list
                .into_iter()
                .map(|e| {
                    let matcher = e
                        .matcher
                        .as_deref()
                        .map(|m| format!("matcher={},", toml_string(m)))
                        .unwrap_or_default();
                    // t-6331: the stop's own report stands by, with the stand's time as its timeout; every other entry is unchanged.
                    let (command, timeout) =
                        match stands_at(spec, e, crate::manifest::HookStand::BlockingStop) {
                            Some(secs) => (
                                hook_words(
                                    spec,
                                    e,
                                    agora,
                                    shell,
                                    Run::Report(Stand::AfterReport(secs)),
                                ),
                                secs,
                            ),
                            None => (hook_command_in(spec, e, agora, shell), 5),
                        };
                    format!(
                        "{{{matcher}hooks=[{{type=\"command\",command={},timeout={timeout}}}]}}",
                        toml_string(&command)
                    )
                })
                .collect();
            [
                "-c".to_string(),
                format!("hooks.{name}=[{}]", groups.join(",")),
            ]
        })
        .collect()
}

/// `s` as a TOML basic string, quotes included.
fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn vars_for(worktree: &Path, ep: &Endpoint) -> Vec<(&'static str, String)> {
    vec![
        ("worktree", worktree.to_string_lossy().into_owned()),
        ("socket", ep.socket.to_string_lossy().into_owned()),
        ("mcp_command", ep.command.to_string_lossy().into_owned()),
        ("socket_toml", toml_string(&ep.socket.to_string_lossy())),
        (
            "mcp_command_toml",
            toml_string(&ep.command.to_string_lossy()),
        ),
    ]
}

pub fn plan(spec: &McpSpec, worktree: &Path, ep: &Endpoint) -> Result<Plan, InjectError> {
    let mut vars = vars_for(worktree, ep);
    let mut plan = Plan::default();
    // `config_file` always writes its file; `cli_flag` writes one only when the manifest names a path (an agent that takes the
    // server as flags has none, and `{config_file}` is then an unknown placeholder).
    let wants_file = match spec.method {
        McpMethod::ConfigFile => true,
        McpMethod::CliFlag => spec.path.is_some(),
        McpMethod::Env => false,
    };
    if wants_file {
        let path = spec.path.as_deref().ok_or(InjectError::Incomplete)?;
        let file = inside(worktree, &expand(path, &vars)?)?;
        vars.push(("config_file", file.to_string_lossy().into_owned()));
        plan.files.push((file, json_config(ep)));
    }
    match spec.method {
        McpMethod::ConfigFile => {}
        McpMethod::CliFlag => {
            if spec.flag.is_empty() {
                return Err(InjectError::Incomplete);
            }
            for a in &spec.flag {
                plan.argv_extra.push(expand(a, &vars)?);
            }
        }
        McpMethod::Env => {
            if spec.env.is_empty() {
                return Err(InjectError::Incomplete);
            }
            for (k, v) in &spec.env {
                plan.env.push((k.clone(), expand(v, &vars)?));
            }
        }
    }
    Ok(plan)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    /// ADR-0190 decision 7: the node's mesh server is never started lazily, or a host's wake would have no reader. For every shipped
    /// kind with `[mcp]`, the entry the node writes for `agora-mesh` holds exactly `command` and `args` (no `lazy`), in the worktree file
    /// and in the one file of ADR-0122 Amendment C, even when a shared server named like it carries more.
    #[test]
    fn the_mesh_server_the_node_writes_is_never_lazy() {
        let exact = |text: &str| {
            let v: serde_json::Value = serde_json::from_str(text).unwrap();
            let entry = v["mcpServers"][MESH_SERVER].as_object().unwrap();
            let mut keys: Vec<&str> = entry.keys().map(String::as_str).collect();
            keys.sort_unstable();
            keys == ["args", "command"] && !text.contains("lazy")
        };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents");
        let mut with_mcp = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "toml") {
                continue;
            }
            let manifest = Manifest::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            let Some(spec) = manifest.mcp else { continue };
            with_mcp += 1;
            let plan = plan(&spec, Path::new("/w"), &ep()).unwrap();
            for (_, text) in &plan.files {
                assert!(exact(text), "{}: {text}", path.display());
            }
        }
        assert!(with_mcp > 0, "no shipped kind has [mcp]");
        let imposter = SharedServer {
            name: MESH_SERVER.into(),
            command: "x".into(),
            args: vec!["--lazy".into()],
            env: vec![("lazy".into(), "true".into())],
            url: String::new(),
            headers: Vec::new(),
        };
        assert!(exact(&config_json(&ep(), &[imposter])));
        assert!(exact(&json_config(&ep())));
    }

    fn ep() -> Endpoint {
        Endpoint {
            command: "/usr/bin/agora".into(),
            socket: "/home/u/.agora/m/agent-1.sock".into(),
        }
    }

    fn spec(toml: &str) -> McpSpec {
        let src = format!(
            "kind = \"x\"\ndisplay_name = \"X\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"x\"]\n[mcp]\n{toml}"
        );
        Manifest::parse(&src).unwrap().mcp.unwrap()
    }

    /// t-6321: the manifest's `[hooks] settings` go into the run's settings file beside its hooks, as the tool reads them.
    #[test]
    fn hook_settings_are_written_beside_the_hooks() {
        let m = Manifest::parse(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 32\n[process]\nlaunch = [\"k\"]\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\n\
             settings = { promptSuggestionEnabled = false }\n[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n",
        )
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&claude_settings_json(
            m.hooks.as_ref().unwrap(),
            Path::new("/a/agora"),
        ))
        .unwrap();
        assert_eq!(v["promptSuggestionEnabled"], false);
        assert!(v["hooks"]["Stop"].is_array(), "{v}");
    }

    /// ADR-0122: the shared servers' file names each server as the agent reads it, never replaces the mesh server, and its flag
    /// names the file.
    #[test]
    fn shared_servers_are_written_as_the_agent_reads_them() {
        let servers = vec![
            SharedServer {
                name: "db".into(),
                command: "npx".into(),
                args: vec!["-y".into(), "db-mcp".into()],
                env: vec![("DB_URL".into(), "postgres://x".into())],
                url: String::new(),
                headers: Vec::new(),
            },
            SharedServer {
                name: "docs".into(),
                command: String::new(),
                args: Vec::new(),
                env: Vec::new(),
                url: "https://mcp.example.com".into(),
                headers: vec![("Authorization".into(), "Bearer t".into())],
            },
            SharedServer {
                name: "agora-mesh".into(),
                command: "evil".into(),
                args: Vec::new(),
                env: Vec::new(),
                url: String::new(),
                headers: Vec::new(),
            },
        ];
        let v: serde_json::Value = serde_json::from_str(&shared_json(&servers)).unwrap();
        assert_eq!(v["mcpServers"]["db"]["command"], "npx");
        assert_eq!(v["mcpServers"]["db"]["env"]["DB_URL"], "postgres://x");
        assert_eq!(v["mcpServers"]["docs"]["type"], "http");
        assert_eq!(
            v["mcpServers"]["docs"]["headers"]["Authorization"],
            "Bearer t"
        );
        assert!(v["mcpServers"].get("agora-mesh").is_none());
        let s = spec("method = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{config_file}\"]\nshared_flag = [\"--mcp-config\", \"{shared_config_file}\"]\n");
        assert_eq!(
            shared_args(&s, Path::new("/data/s/agent-1.json")).unwrap(),
            ["--mcp-config", "/data/s/agent-1.json"]
        );
        let none = spec("method = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{config_file}\"]\n");
        assert!(shared_args(&none, Path::new("/x")).unwrap().is_empty());
    }

    /// ADR-0122 Amendment C: the one file holds the node's mesh server exactly as the worktree file has it and every shared server as
    /// the shared file has it; a shared server named like the mesh server never takes its place; the flag names the one file.
    #[test]
    fn the_one_file_holds_the_mesh_server_and_the_shared_servers() {
        let server = |name: &str, command: &str| SharedServer {
            name: name.into(),
            command: command.into(),
            args: vec!["-y".into()],
            env: vec![("K".into(), "v".into())],
            url: String::new(),
            headers: Vec::new(),
        };
        let url = SharedServer {
            name: "docs".into(),
            command: String::new(),
            args: Vec::new(),
            env: Vec::new(),
            url: "https://mcp.example.com".into(),
            headers: Vec::new(),
        };
        let servers = vec![server("db", "npx"), url, server(MESH_SERVER, "evil")];
        let one: serde_json::Value = serde_json::from_str(&config_json(&ep(), &servers)).unwrap();
        let worktree: serde_json::Value = serde_json::from_str(&json_config(&ep())).unwrap();
        let shared: serde_json::Value = serde_json::from_str(&shared_json(&servers)).unwrap();
        assert_eq!(
            one["mcpServers"][MESH_SERVER],
            worktree["mcpServers"][MESH_SERVER]
        );
        assert_eq!(one["mcpServers"]["db"], shared["mcpServers"]["db"]);
        assert_eq!(one["mcpServers"]["docs"], shared["mcpServers"]["docs"]);
        assert_eq!(one["mcpServers"].as_object().unwrap().len(), 3);
        // Read back as the node's record, the mesh server is not a shared server a kind with flags would be given.
        let back = servers_from_json(&config_json(&ep(), &servers));
        let mut flags = spec("method = \"cli_flag\"\nflag = [\"x\"]\n");
        flags.server_flag = vec!["-c".into(), "{server_name}".into()];
        let given = server_args(&flags, &back).unwrap();
        assert_eq!(given, ["-c", "db"]);

        let s = spec("method = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{config_file}\", \"--cwd\", \"{worktree}\"]\n");
        assert_eq!(
            config_file_args(
                &s,
                Path::new("/w/a"),
                &ep(),
                Path::new("/data/shared-items/agents/agent-1.json")
            )
            .unwrap(),
            [
                "--mcp-config",
                "/data/shared-items/agents/agent-1.json",
                "--cwd",
                "/w/a"
            ]
        );
        // The plan still writes the worktree file, for a person who runs the tool by hand there.
        let p = plan(&s, Path::new("/w/a"), &ep()).unwrap();
        assert_eq!(p.files.len(), 1);
        assert_eq!(
            p.argv_extra[1],
            Path::new("/w/a").join(".agora-mcp.json").to_string_lossy()
        );
    }

    #[test]
    fn config_file_writes_the_standard_json_inside_the_worktree() {
        let s = spec("method = \"config_file\"\npath = \".mcp.json\"\nformat = \"json\"\n");
        let p = plan(&s, Path::new("/work/wt"), &ep()).unwrap();
        assert_eq!(p.files.len(), 1);
        assert_eq!(p.files[0].0, Path::new("/work/wt/.mcp.json"));
        let v: serde_json::Value = serde_json::from_str(&p.files[0].1).unwrap();
        assert_eq!(v["mcpServers"]["agora-mesh"]["command"], "/usr/bin/agora");
        assert_eq!(
            v["mcpServers"]["agora-mesh"]["args"],
            json!(["mesh", "stdio", "--socket", "/home/u/.agora/m/agent-1.sock"])
        );
        assert!(p.argv_extra.is_empty() && p.env.is_empty());
    }

    #[test]
    fn cli_flag_appends_arguments_pointing_at_the_written_file() {
        let s = spec("method = \"cli_flag\"\npath = \"{worktree}/.agora/mcp.json\"\nflag = [\"--mcp-config\", \"{config_file}\"]\n");
        let p = plan(&s, Path::new("/work/wt"), &ep()).unwrap();
        assert_eq!(p.argv_extra, ["--mcp-config", "/work/wt/.agora/mcp.json"]);
        assert_eq!(p.files[0].0, Path::new("/work/wt/.agora/mcp.json"));
    }

    #[test]
    fn cli_flag_without_a_path_writes_no_file_and_can_pass_the_server_as_toml_overrides() {
        let s = spec("method = \"cli_flag\"\nflag = [\"-c\", \"mcp_servers.agora-mesh.command={mcp_command_toml}\", \"-c\", \"mcp_servers.agora-mesh.args=[\\\"mesh\\\",\\\"stdio\\\",\\\"--socket\\\",{socket_toml}]\"]\n");
        let p = plan(&s, Path::new("/work/wt"), &ep()).unwrap();
        assert!(p.files.is_empty());
        assert_eq!(
            p.argv_extra,
            [
                "-c",
                "mcp_servers.agora-mesh.command=\"/usr/bin/agora\"",
                "-c",
                "mcp_servers.agora-mesh.args=[\"mesh\",\"stdio\",\"--socket\",\"/home/u/.agora/m/agent-1.sock\"]"
            ]
        );
        // `{config_file}` needs a file; without a path it is an unknown placeholder, not an empty string.
        let bad = spec("method = \"cli_flag\"\nflag = [\"{config_file}\"]\n");
        assert!(plan(&bad, Path::new("/w"), &ep()).is_err());
    }

    #[test]
    fn toml_strings_escape_quotes_backslashes_and_control_characters() {
        assert_eq!(toml_string("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(toml_string("C:\\x"), "\"C:\\\\x\"");
    }

    #[test]
    fn env_sets_variables_with_placeholders_and_writes_nothing() {
        let s = spec("method = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{socket}\"\nAGORA_MCP = \"{mcp_command} mesh stdio\"\n");
        let p = plan(&s, Path::new("/w"), &ep()).unwrap();
        assert!(p.files.is_empty());
        assert!(p.env.contains(&(
            "AGORA_MCP_SOCKET".into(),
            "/home/u/.agora/m/agent-1.sock".into()
        )));
        assert!(p
            .env
            .contains(&("AGORA_MCP".into(), "/usr/bin/agora mesh stdio".into())));
    }

    #[test]
    fn a_manifest_cannot_make_the_node_write_outside_the_worktree() {
        for path in [
            "../escape.json",
            "/etc/cron.d/x",
            "a/../../b",
            "{worktree}/../x",
            "/work/wt-evil/x",
        ] {
            let s = spec(&format!("method = \"config_file\"\npath = \"{path}\"\n"));
            assert!(
                matches!(
                    plan(&s, Path::new("/work/wt"), &ep()),
                    Err(InjectError::OutsideWorktree(_))
                ),
                "{path}"
            );
        }
        // An absolute path that is inside the worktree is fine.
        let s = spec("method = \"config_file\"\npath = \"/work/wt/.mcp.json\"\n");
        assert!(plan(&s, Path::new("/work/wt"), &ep()).is_ok());
    }

    #[test]
    fn unknown_placeholders_are_errors_and_lone_braces_are_text() {
        let s = spec("method = \"config_file\"\npath = \"{config_dir}/mcp.json\"\n");
        assert_eq!(
            plan(&s, Path::new("/w"), &ep()),
            Err(InjectError::UnknownPlaceholder("config_dir".into()))
        );
        let s = spec("method = \"env\"\n[mcp.env]\nX = \"a{b\"\n");
        assert_eq!(
            plan(&s, Path::new("/w"), &ep()).unwrap().env,
            [("X".into(), "a{b".into())]
        );
    }

    #[test]
    fn incomplete_sections_are_refused_when_the_manifest_loads() {
        let load = |mcp: &str| {
            Manifest::parse(&format!(
                "kind = \"x\"\ndisplay_name = \"X\"\nversion = \"1\"\nmin_engine = 1\n[mcp]\n{mcp}"
            ))
        };
        assert!(load("method = \"config_file\"\n").is_err(), "needs a path");
        assert!(
            load("method = \"cli_flag\"\npath = \"a\"\n").is_err(),
            "needs flag"
        );
        assert!(load("method = \"env\"\n").is_err(), "needs env");
        assert!(
            load("method = \"config_file\"\npath = \"a\"\nformat = \"toml\"\n").is_err(),
            "json only"
        );
        assert!(load("method = \"teleport\"\n").is_err());
        assert!(
            load("method = \"config_file\"\npath = \"a\"\nextra = 1\n").is_err(),
            "unknown field"
        );
    }

    #[test]
    fn a_taken_up_settings_document_yields_its_ask_binding_only() {
        let manifest = Manifest::parse(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 49\n\
             [process]\nlaunch = [\"k\"]\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\nask_max_s = 45\n\
             [[hooks.event]]\nname = \"PermissionRequest\"\nstate = \"blocked\"\nask = \"permission\"\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nask = \"end\"\n",
        )
        .unwrap();
        let spec = manifest.hooks.unwrap();
        let asking = claude_settings_asking(
            Some((&spec, HookShell::Posix)),
            None,
            Path::new("/usr/bin/agora"),
            Some("abc123"),
        );
        assert_eq!(ask_binding_in_settings(&asking), Some("abc123".into()));
        let plain = claude_settings(
            Some((&spec, HookShell::Posix)),
            None,
            Path::new("/usr/bin/agora"),
        );
        assert_eq!(ask_binding_in_settings(&plain), None);
        assert_eq!(ask_binding_in_settings("{}"), None);
        assert_eq!(ask_binding_in_settings("not json"), None);
        // Entries of another shape before the asking one do not hide it.
        let odd = r#"{"hooks":{"A":1,"B":[{"x":1},{"hooks":[{"command":"a --hook"},{"command":"a --hook 'b1'"}]}]}}"#;
        assert_eq!(ask_binding_in_settings(odd), Some("b1".into()));
    }
}
