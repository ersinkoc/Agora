//! L1 agent manifests: parsing and validation (docs/specs/agent-manifest.md).

use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;

/// Highest manifest `min_engine` this engine can run. 2: `[[launch.option]]` (ADR-0059). 3: `[[launch.setting]]` (ADR-0066). 4: `[accounts] credential_env` (ADR-0084). 5: `[quota]` (ADR-0091).
/// 6: `[structured] allow_always` (ADR-0101). 7: `[mcp] shared_flag` (ADR-0122). 8: `state = "hold"` rules (ADR-0117).
/// 9: `[[anchor]]` and the anchored regions `below`, `above`, `between` (ADR-0117 decision 3). 10: `[status_line]` (ADR-0091 step 4).
/// 11: `[mcp] server_flag` and `server_url_flag` (ADR-0122 decision 5).
/// 12: `[accounts] default_login` (ADR-0149).
/// 13: `install_dirs`, the folders the tool's own installer puts its program in (#1262).
/// 14: `[reply]`, how to read the agent's last reply from its session file (ADR-0150).
/// 15: `[reply] person_text_type`, for distinct input and output parts (ADR-0150).
/// 16: `[reply] person_origin` and `person_skip_flags`, for tools that write their own notices as the person's (ADR-0150).
/// 17: `[skills] env` and `layout = "skills_folder"`, shared skills for a kind started through an adapter (ADR-0122, M8.4).
/// 18: `[status_line] windows_bash_env`, the status line on Windows (ADR-0091 step 4, t-823).
/// 19: `[hooks] format = "codex_config_flags"`, hooks given as `-c` arguments with no file (ADR-0118 step 4, t-2321).
/// 20: `[skills] layout = "codex_plugin_cache"` with `{plugin_id}` in its flag (ADR-0122 Amendment B, t-2316).
/// 21: `[hooks] windows_shell = "powershell"`, hooks given as arguments on Windows (ADR-0118 step 5, t-2569).
/// 22: `[mcp] shared_in_config`, the mesh server and the shared servers in one file outside the worktree (ADR-0122 Amendment C, t-2318).
/// 24: `[skills] env = "WRONGSTACK_SKILLS_DIRS"`, a variable that names the `skills/` folder below the node's folder (M8.4, t-4539).
/// 25: `[accounts] credential_fd_env`, a login given on a pipe the agent inherits (ADR-0162 (b), t-5251).
/// 26: `[hooks] windows_shell = "git_bash"`, a hooks file on Windows whose commands the tool runs in Git Bash (ADR-0118, t-5183).
/// 27: `[transcript]`, the format of the session file a terminal agent's Chat view is read from (ADR-0168, t-5520).
/// 28: `[transcript] format = "codex.rollout.v1"`, Codex's rollout files (ADR-0168 step 4, t-5520).
/// 29: `[transcript] format = "wrongstack.jsonl.v1"`, WrongStack's session files (ADR-0168 step 4, t-5520).
/// 30: `[reply] person_result_type`, a person's-role message holding tool output never starts a turn (ADR-0150, t-5520 S4b).
/// 31: `[waits]`, the screens that wait for the person before the input box can be used, and a `[paste_fold]` placeholder's `chars`
/// count (t-6193).
/// 32: `[hooks] settings`, fixed on/off settings the node writes into a `claude_settings_json` hooks file (t-6321).
/// 33: `[[hooks.event]] mail`, the event's part in telling the agent of its unread mesh mail (ADR-0175 decision 1, t-6330).
/// 34: `[hooks] stand` and `stand_max_s`, how the agent stands by in its `Stop` hook for its next direct item (ADR-0175 decision 1,
/// t-6331).
/// 35: `[quota.command]`, a tool's plan windows read from a command it offers (ADR-0091 Amendment A, t-6515).
/// 36: `[sessions] id_after`, a session id that is the part of the recorded one after a separator (ADR-0154, t-6786).
/// 37: `[sessions] id_filename`, check a ledger id without scanning session contents (ADR-0179).
/// 38: [sessions] append_system_prompt, a terminal tool supporting --append-system-prompt.
/// 39: [update] explicit check result templates (ADR-0181).
/// 40: [hooks] windows_powershell_min_version, a version-gated fallback for a Claude hooks file (ADR-0118, t-6723).
/// 41: `[resume] fork_args`, the arguments with which a resume continues under a new id the node chose (ADR-0118 Amendment D).
/// 42: `[host]`, a terminal agent that speaks the host protocol: it reports its own events and takes its wake as a notification
/// (ADR-0190).
/// 43: `{config_dir}` may start a `[usage.file]` or `[session.file]` glob: the run's account folder when it was started in one
/// (`[accounts] config_dir_env`, ADR-0134), else the kind's `[sessions] config_dir` (t-6641).
/// 44: `[accounts] credential_fd_env` may name two logins (t-6741): a start still passes one, the others are set nowhere.
/// 45: `[[launch.option]] off_args`, what a resume adds for a permission-skipping option it does not restore (ADR-0060 Amendment B, t-11427).
/// 46: optional `[host] features_path` for a host probe (ADR-0190 Amendment B).
/// 47: `[paste]`, how the kind takes an image the person pastes (ADR-0199).
/// 48: `[process] end_own_scope` opts out of ending detached helpers on Linux (t-11976).
/// 49: `[[hooks.event]] ask` and `[hooks] ask_max_s`, a permission prompt answered from the window through a waiting hook (ADR-0200
/// layer 1, t-12291).
/// 50: `[usage.file] session` and `copy`, a session file a running tool moved its conversation into is still its own, and the lines
/// it copied add nothing (ADR-0042 point 2, t-12333).
/// 51: `[host] answers`, a host whose approvals are answered from the window over its prompt's own connection (ADR-0190
/// Amendment C, host protocol version 3, t-12314).
/// 52: `one_write`, a kind whose box must get a prompt's text in one write, never its first character alone.
/// 53: `[resume]` with only `continue`, the sentence a chat kind (`[structured] acp`) gets as a prompt (ADR-0060 Amendment A, item 4).
/// 54: `[sessions] format = "document"`, a chat kind's (`[structured] acp`, the built-in bridge) sessions read from the head of one JSON
/// document each, picked and resumed only by `session/load` (ADR-0154 Amendment A).
/// 55: `[hooks] tool` and `call`, and `[[hooks.event]] call`: where a hook's input names the tool call, and which event is before and
/// which after it (ADR-0161 Amendment B, t-15492).
/// 56: `[mcp] unasked_rule`, how the tool's own settings name one of the mesh server's tools that it need not ask for (ADR-0213).
/// 57: `[hooks] windows_direct`, a hooks file whose reports the tool starts without a shell on Windows (t-19338).
pub const ENGINE_VERSION: u32 = 57;

/// Longest stable agent-kind id. Kinds are ASCII, so this is both bytes and characters.
pub const MAX_KIND_BYTES: usize = 64;

/// The most install folders a manifest names (`install_dirs`), and the longest one.
pub const MAX_INSTALL_DIRS: usize = 4;
pub const MAX_INSTALL_DIR_BYTES: usize = 200;
/// #1262: home folders that are never install folders: the folders of secrets the node keeps from agents (`SECRET_HOME_FOLDERS` in
/// agora-node's sandbox; keep the two lists together) and the node's own default folder.
const NOT_INSTALL_DIRS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".kube",
    ".docker",
    ".azure",
    ".config/gcloud",
    ".config/gh",
    ".agora",
];

/// ADR-0066: most `[[launch.setting]]`s one manifest may declare, most allowed values one may list, and most arguments one may add.
pub const MAX_LAUNCH_SETTINGS: usize = 8;
const MAX_SETTING_VALUES: usize = 32;

/// Most `[[launch.option]]`s one manifest may declare, and most arguments one option may add.
pub const MAX_LAUNCH_OPTIONS: usize = 8;
const MAX_OPTION_ARGS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// Not valid TOML for this schema.
    Parse(String),
    /// A field is present but unusable; `field` names it (never user-facing text).
    Invalid { field: String },
    /// The manifest needs a newer engine.
    EngineTooOld { required: u32, supported: u32 },
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "manifest parse error: {e}"),
            Self::Invalid { field } => write!(f, "manifest field is invalid: {field}"),
            Self::EngineTooOld {
                required,
                supported,
            } => {
                write!(f, "manifest needs engine {required}, this is {supported}")
            }
        }
    }
}

impl std::error::Error for ManifestError {}

/// State a rule reports. Mirrors the protocol states a screen can prove.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleState {
    Working,
    Blocked,
    Idle,
    Done,
    /// ADR-0117 decision 2 (engine 8): when this is the highest-priority matching rule, detection stops and the state stays as it is
    /// (a transcript viewer, a model picker: a full-screen view whose old text lower rules would read).
    Hold,
}

/// One condition on a region's text.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub contains: Option<String>,
    pub regex: Option<String>,
}

/// A screen rule. A rule matches when its own `contains`/`regex` (if any) match, every `all` condition
/// matches, at least one `any` condition matches (if `any` is non-empty), and no `not` condition matches.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub state: RuleState,
    pub priority: i32,
    pub region: String,
    pub contains: Option<String>,
    pub regex: Option<String>,
    #[serde(default)]
    pub all: Vec<Condition>,
    #[serde(default)]
    pub any: Vec<Condition>,
    #[serde(default)]
    pub not: Vec<Condition>,
}

/// The most `[process] names` a manifest may list, and the longest one in bytes.
pub const MAX_PROCESS_NAMES: usize = 8;
pub const MAX_PROCESS_NAME_BYTES: usize = 64;

/// `[process] names` (ADR-0094): file names, never paths or text to show: 1 to [`MAX_PROCESS_NAME_BYTES`] bytes with no separator,
/// space, control or hidden character, and at most [`MAX_PROCESS_NAMES`] of them.
fn foreground_names(names: &[String]) -> bool {
    names.len() <= MAX_PROCESS_NAMES
        && names.iter().all(|n| {
            !n.is_empty()
                && n.len() <= MAX_PROCESS_NAME_BYTES
                && n != "."
                && n != ".."
                && !n.chars().any(|c| {
                    c == '/'
                        || c == '\\'
                        || c.is_whitespace()
                        || c.is_control()
                        || agora_core::text::is_hidden(c)
                })
        })
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Process {
    /// Whether a stop also ends detached helpers in the agent's Linux scope. Absent means yes.
    #[serde(default)]
    pub end_own_scope: Option<bool>,
    /// ADR-0094: the program names this kind runs as (the executable's file name the system reports for a process, `claude`,
    /// `claude.exe`). A plain terminal whose foreground program has one of them runs this kind inside it, and this kind's screen
    /// rules read it. Compared exactly (ignoring ASCII case on Windows, `agora_platform::same_program_name`), never with arguments or
    /// a path. None listed: [`Manifest::program_names`] takes the kind's own ACP program.
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub launch: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Resume {
    /// The command that continues a terminal agent's session. Empty only for a chat kind that gives nothing but `continue` (engine 53).
    #[serde(default)]
    pub argv: Vec<String>,
    /// ADR-0060 Amendment A: the resume command with a first message, for a tool that takes one (`claude --resume {session_id}
    /// "{continue}"`): `{session_id}` and `{continue}` are replaced, and the message is one argument, never part of a shell string. Used
    /// only when the node brings back by itself an agent that was working. Empty: the kind is resumed as usual and gets no message.
    #[serde(default)]
    pub continue_argv: Vec<String>,
    /// A command that starts the session under the same id from nothing (`claude --session-id {session_id}`), for a tool that writes
    /// no session until the first message, so `argv` finds nothing to resume in an agent that was never spoken to. The node uses it
    /// only for the next restart after a resume that failed within [`FRESH_WINDOW_SECS`] seconds of starting. Empty: never. Only for a
    /// tool that refuses to start a new session over an existing id, so a failed resume of a real conversation is never overwritten.
    #[serde(default)]
    pub fresh_argv: Vec<String>,
    /// The sentence `{continue}` stands for: that the session was cut off by a restart, to check the state of what it was doing first
    /// and then carry on. Words are data, so they live here and not in the node's Rust. Alone in `[resume]` (a chat kind, engine 53) it is
    /// sent as a prompt once the conversation is loaded.
    #[serde(default, rename = "continue")]
    pub continue_text: Option<String>,
    /// ADR-0118 Amendment D: arguments added to `argv` and `continue_argv` (never `fresh_argv`) so the resumed conversation goes on
    /// under a new id the node chose and wrote down before the launch (`--fork-session --session-id {new_session_id}` for Claude Code).
    /// `{new_session_id}` appears exactly once. Empty: the tool continues under whatever id it picks, as before. Engine 41.
    #[serde(default)]
    pub fork_args: Vec<String>,
}

/// ADR-0118 Amendment D: the placeholder in `[resume] fork_args` for the id the node chose for the resumed conversation.
pub const NEW_SESSION_ID: &str = "{new_session_id}";

/// How soon after a resume starts its failure counts as "there was nothing to resume" (`[resume] fresh_argv`).
pub const FRESH_WINDOW_SECS: u64 = 30;

/// The longest `[resume] continue` sentence, in bytes.
pub const MAX_CONTINUE_BYTES: usize = 512;

/// `[session]` (ADR-0060): how the node learns a terminal agent's own session id, which `[resume]` needs after a restart. Either the
/// node chooses it (`id_args`) or it reads it from the file the agent writes (`[session.file]`), not both.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSpec {
    /// Arguments added to the first launch, with `{session_id}` replaced by an id the node chooses (a random v4 UUID) and records
    /// before anything else is said about the agent, for example `["--session-id", "{session_id}"]`. Not added to a restart or a resume.
    #[serde(default)]
    pub id_args: Vec<String>,
    pub file: Option<SessionFile>,
}

/// `[session.file]`: the session file an agent writes, whose first line names the session and its working directory.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionFile {
    /// Starts with `{home}/`; `*` matches within one path component.
    pub glob: String,
    /// The first line must have this value at this path.
    pub select: Option<UsageSelect>,
    /// Dotted paths in the first line (a JSON object): the session id, and the working directory it was started in.
    pub id: String,
    pub cwd: String,
}

/// An L3 adapter process that speaks the adapter protocol for this agent kind (docs/specs/adapter-protocol.md).
/// A kind with `[adapter]` is driven through it instead of a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterSpec {
    /// Program and arguments; the first element is the program.
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// The agent speaks the Agent Client Protocol over stdio (L2, `[structured] acp = { argv = [...] }`). The node drives it through
/// the ACP bridge (`agora acp-bridge`, `agora-adapters::acp`), which looks like an L3 adapter to everything else.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcpSpec {
    /// Program and arguments of the agent in ACP mode; the first element is the program.
    pub argv: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// ADR-0059: one `[[launch.option]]`, a named choice made when an agent starts. Its `args` are added to the launch command (a terminal
/// kind) or to the ACP server command (`[structured] acp`); `label` is a Fluent message id the clients show.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchOption {
    pub id: String,
    pub label: String,
    pub args: Vec<String>,
    /// The option makes the agent act without asking (a permission-skipping flag). Never preselected, confirmed in the window,
    /// signed, audited and badged; the node's `skip_permissions` policy decides whether it may be used at all.
    #[serde(default)]
    pub skips_permissions: bool,
    /// Engine 45: for a `skips_permissions` option, the arguments that turn it off (`--no-yolo`). A resume of a conversation that
    /// keeps its launch options adds them when it does not restore the option, so a tool that keeps auto-approve in its own session
    /// does not carry it across a resume nobody re-confirmed.
    #[serde(default)]
    pub off_args: Vec<String>,
}

/// ADR-0066: one `[[launch.setting]]`, a value chosen when an agent starts (`model`, `effort`, `mode`, ...). Each `{value}` in `args`
/// is replaced by the chosen value (a [`valid_setting_value`], so it is one argument and never another flag); the arguments are
/// added to the launch command (a terminal kind) or to the ACP server command (`[structured] acp`). `label` is a Fluent message id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchSetting {
    pub id: String,
    pub label: String,
    pub args: Vec<String>,
    /// The values a start may choose, in the order a client lists them. Empty: any [`valid_setting_value`] (a model name, which the
    /// tool itself checks).
    #[serde(default)]
    pub values: Vec<String>,
    /// What the tool uses when nothing is chosen, for a client to show; never added to the command by the node.
    #[serde(default)]
    pub default: Option<String>,
}

impl LaunchSetting {
    /// The arguments for `value`, or `None` when the value is not one this setting takes.
    pub fn args_for(&self, value: &str) -> Option<Vec<String>> {
        let allowed = valid_setting_value(value)
            && (self.values.is_empty() || self.values.iter().any(|v| v == value));
        allowed.then(|| {
            self.args
                .iter()
                .map(|a| a.replace("{value}", value))
                .collect()
        })
    }
}

/// ADR-0066: a value a start may give a setting. It ends up inside one argument of the agent's command line, so it is a plain token
/// (letters, digits, `.`, `_`, `:`, `/`, `@`, `+`, `-`; at most 128), and it never starts with `-` (it cannot become a flag) or with a
/// character a quoted template could break out of (no quote, no space, no `=`).
pub fn valid_setting_value(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '@' | '+' | '-')
        })
}

/// `[launch]`: what may be chosen when an agent starts (ADR-0059 options, ADR-0066 settings).
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    #[serde(default)]
    pub option: Vec<LaunchOption>,
    #[serde(default)]
    pub setting: Vec<LaunchSetting>,
}

/// `[structured]`: the ways an agent can be driven without a terminal. Keys this engine does not know yet (`adapter` as a registry
/// name) are accepted and ignored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Structured {
    pub acp: Option<AcpSpec>,
    /// ADR-0101: `false` for a kind found to keep an "always" answer beyond its session: the node then never offers the person the
    /// always answer for it. Needs `min_engine = 6`, so an older engine (which would ignore the key and offer it) refuses the manifest.
    pub allow_always: Option<bool>,
}

impl Structured {
    /// ADR-0101: whether the node may offer "always" for this kind (the default: yes).
    pub fn offers_always(&self) -> bool {
        self.allow_always != Some(false)
    }
}

/// How the node hands an agent its own mesh MCP server (docs/specs/agent-manifest.md `[mcp]`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpSpec {
    pub method: McpMethod,
    /// `config_file` (required) and `cli_flag` (optional, for agents that take the server as flags and need no file): where to
    /// write the config, inside the agent's worktree.
    pub path: Option<String>,
    /// Only `json` for now.
    pub format: Option<String>,
    /// `cli_flag`: arguments appended to the launch command.
    #[serde(default)]
    pub flag: Vec<String>,
    /// `env`: variables set for the agent.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// ADR-0122 (engine 7): arguments that give the agent the owner's shared MCP servers too, appended only when it gets any. The
    /// node writes them to a file of its own, outside the worktree and readable by its user only (they may hold secrets), named by
    /// `{shared_config_file}`. A kind without it is given no shared MCP server.
    #[serde(default)]
    pub shared_flag: Vec<String>,
    /// ADR-0122 decision 5 (engine 11): for a kind that takes MCP servers as flags (Codex's `-c mcp_servers.NAME...`), the arguments for
    /// one more server that runs a program, repeated per shared server: `{server_name}`, `{server_command_toml}`, `{server_args_toml}`
    /// and `{server_env_toml}` (TOML values). A server's values reach the command line only when they hold no secret (a server that
    /// names one is given as the node's launcher, whose arguments name no secret, ADR-0122 Amendment A).
    #[serde(default)]
    pub server_flag: Vec<String>,
    /// The same for a server at a URL: `{server_name}`, `{server_url_toml}`, `{server_headers_toml}`. A kind without it is given no
    /// URL server (one whose headers name a secret goes through the node's bridge, a program, ADR-0133).
    #[serde(default)]
    pub server_url_flag: Vec<String>,
    /// ADR-0122 Amendment C (engine 22): the kind takes one MCP file only (a second `flag` replaces the first, WrongStack's
    /// `--mcp-config`). An agent that gets shared servers is given one file of the node's own outside the worktree holding
    /// `agora-mesh` and them, named by `{config_file}` in `flag` instead of the worktree file; one that gets none launches as without
    /// it. Only with `method = "cli_flag"`, `format = "json"`, a `path` and a `flag` naming `{config_file}`; never with
    /// `shared_flag`, `server_flag` or `server_url_flag`.
    #[serde(default)]
    pub shared_in_config: bool,
    /// ADR-0213 (engine 56): how a rule of the tool's own permissions names one tool of the mesh server (`{tool}`). The node writes such
    /// rules into the run's settings file only where the machine's person chose it, and only for the tools of its own list
    /// ([`crate::inject::MESSAGE_TOOLS`]). Only with `[hooks] format = "claude_settings_json"`.
    pub unasked_rule: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpMethod {
    ConfigFile,
    CliFlag,
    Env,
}

/// ADR-0190 decision 1 (`[host]`, engine 42): the kind's program can act as a host (it reports its own events on the report socket and
/// takes its wake as an MCP notification) when started with `args`. Whether this program does is asked once with `probe` (its own
/// `--version --json`, a fixed argv): its JSON answer holds the tool's host protocol version at `version_path` and the list of Agora
/// protocol versions it speaks at `versions_path`. The node hosts it when that list holds a version from `min` up to the highest the
/// node speaks; otherwise the kind runs as without the section (screen rules, the typed wake).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostSpec {
    /// Added to the launch command in host mode (WrongStack: `--from-agora`).
    pub args: Vec<String>,
    /// The arguments the program is probed with (WrongStack: `--version --json`).
    pub probe: Vec<String>,
    /// Dotted path in the probe's JSON to the tool's own host protocol version (an integer).
    pub version_path: String,
    /// Dotted path in the probe's JSON to the Agora protocol versions the tool can speak (a list of integers).
    pub versions_path: String,
    /// Optional dotted path to the host features array (engine 46).
    pub features_path: Option<String>,
    /// The lowest protocol version the node will host (at least 1).
    pub min: u32,
    /// ADR-0190 Amendment C (engine 51): the node may speak host protocol version 3 with this kind, whose approval prompts are
    /// answered from the window over the prompt's own connection. Absent or `false`: the node's ceiling for the kind stays 2.
    #[serde(default)]
    pub answers: Option<bool>,
}

/// Most words in `[host] args` and `[host] probe`, and the longest word.
pub const MAX_HOST_ARGS: usize = 4;
pub const MAX_HOST_ARG: usize = 64;
/// The longest `[host]` dotted path.
pub const MAX_HOST_PATH: usize = 128;

impl HostSpec {
    /// ADR-0190 decision 1 and its Security part: `args` and `probe` are 1 to [`MAX_HOST_ARGS`] options, each a word of letters, digits
    /// and `-` that starts with `-` (the probe is run unconfined, with no shell, but a manifest is third-party input: no word can name a
    /// subcommand such as `update` or `login`, or read as more than an option), the two paths are dotted words of `A-Za-z0-9_`, and
    /// `min` is at least 1.
    pub fn valid(&self) -> bool {
        let words = |argv: &[String]| {
            (1..=MAX_HOST_ARGS).contains(&argv.len())
                && argv.iter().all(|w| {
                    (2..=MAX_HOST_ARG).contains(&w.len())
                        && w.starts_with('-')
                        && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        };
        let path = |p: &str| {
            (1..=MAX_HOST_PATH).contains(&p.len())
                && p.split('.').all(|part| {
                    !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })
        };
        words(&self.args)
            && words(&self.probe)
            && path(&self.version_path)
            && path(&self.versions_path)
            && self.features_path.as_deref().is_none_or(path)
            && self.min >= 1
    }

    /// ADR-0190 Amendment C: whether the manifest turns version 3 on (`answers = true`).
    pub fn answers(&self) -> bool {
        self.answers == Some(true)
    }
}

/// How the numbers in a usage file are to be read (ADR-0042): each line is a JSON object, the paths are dotted object keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageMode {
    /// Every selected line is one more use: add it.
    Delta,
    /// Every selected line is the running total of the session: report the growth since the last one.
    Total,
}

/// A line must have `path` equal to `equals` to count as a usage line.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageSelect {
    pub path: String,
    pub equals: String,
}

/// `[usage.file]`: the file an agent writes its own usage to (ADR-0042).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageFile {
    /// Starts with `{home}/`; `*` matches within one path component.
    pub glob: String,
    /// Only `jsonl`.
    pub format: Option<String>,
    pub select: Option<UsageSelect>,
    /// The agent's working directory as the file records it; a file whose directory is not the agent's worktree is not the agent's.
    pub cwd: String,
    /// The latest value seen on any line is used for later usage lines (a line that has it uses its own).
    pub model: String,
    pub input: String,
    pub output: String,
    /// Prompt-side tokens counted in `input` as well (Claude Code reports them apart).
    pub cache_read: Option<String>,
    pub cache_write: Option<String>,
    /// A usage line whose value at this path was seen before is skipped (Claude Code repeats a message on several lines).
    pub dedupe: Option<String>,
    pub mode: UsageMode,
    /// Engine 50 (ADR-0042 point 2, t-12333): the session a line was written for, as the line itself records it. With a peer in
    /// the folder, a file whose name does not hold the agent's own session id is still the agent's when its newest line names that id
    /// here (Claude Code 2.1.352 moves a running conversation into a new file and keeps its own id on every line); only the lines that
    /// name it count from such a file.
    #[serde(default)]
    pub session: Option<String>,
    /// Engine 50 (t-12333): a line that has a value at this path is a copy of a line of an earlier session (Claude Code's
    /// `forkedFrom`, written when it moves a conversation into a new file): it adds nothing, so what was counted once is not again.
    #[serde(default)]
    pub copy: Option<String>,
}

/// `[usage]`: other keys (`quota_profiles`) are accepted and not read yet.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UsageSpec {
    pub source: Option<String>,
    pub file: Option<UsageFile>,
    /// `[usage.model_map]` (ADR-0021): the model id the agent reports → the price catalog's `provider/model` id. The node reports the
    /// mapped id with the agent's usage, so the hub prices it; an id not listed is reported as the agent gave it. At most
    /// [`MAX_MODEL_MAP`] entries of at most [`MAX_MODEL_ID`] bytes each.
    #[serde(default)]
    pub model_map: BTreeMap<String, String>,
}

/// ADR-0150 `[reply]`: how to read the agent's last reply from the session file its `[usage.file]` names (the same file the node's usage
/// reader binds to the run, so a kind with `[reply]` must have `[usage.file]`). A record `select` names holds one message: its role at
/// ADR-0166: the kind's own updater, which the node may run for a program the owner installed outside `<AGORA_HOME>/agents/`. Older
/// engines ignore it (they offer no self-update). Each argv's first word is the kind's own program (`[process] launch`'s first, a bare
/// name), and every other word is [`update_arg_ok`]: no space, quote or shell character, so even a Windows `.cmd` shim gets nothing it
/// could read as a command. `check` is a run that changes nothing (`wstack update --check-only`); `version` (default: the program and
/// `--version`) prints the version, read whole or by `version_regex`'s first group. A manifest that breaks these is refused.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateSpec {
    pub command: Vec<String>,
    #[serde(default)]
    pub check: Vec<String>,
    #[serde(default)]
    pub version: Vec<String>,
    #[serde(default)]
    pub version_regex: String,
    #[serde(default)]
    pub check_current: String,
    #[serde(default)]
    pub check_available: String,
}

/// Most words in one `[update]` argv, and the longest word.
pub const MAX_UPDATE_ARGS: usize = 8;
pub const MAX_UPDATE_ARG: usize = 64;
/// The longest `[update] version_regex`.
pub const MAX_UPDATE_REGEX: usize = 256;

/// An `[update]` word after the program: 1 to [`MAX_UPDATE_ARG`] bytes of `A-Z a-z 0-9 . _ = : / @ + -`, not starting with `@` or `+`
/// (no response file, no `+` sigil a shell or `cmd.exe` could read).
pub fn update_arg_ok(a: &str) -> bool {
    !a.is_empty()
        && a.len() <= MAX_UPDATE_ARG
        && !a.starts_with(['@', '+'])
        && a.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._=:/@+-".contains(&b))
}

impl UpdateSpec {
    /// The version probe's argv: `version`, or the program and `--version`.
    pub fn version_argv(&self, program: &str) -> Vec<String> {
        if self.version.is_empty() {
            vec![program.to_string(), "--version".to_string()]
        } else {
            self.version.clone()
        }
    }

    fn valid_check_templates(&self) -> bool {
        let current = &self.check_current;
        let available = &self.check_available;
        if current.is_empty() && available.is_empty() {
            return true;
        }
        let valid = |s: &str| {
            s.len() <= MAX_UPDATE_REGEX
                && !s.chars().any(char::is_control)
                && s.matches("{version}").count() == 1
                && !s
                    .replace("{version}", "")
                    .replace("{latest}", "")
                    .contains(['{', '}'])
        };
        !self.check.is_empty()
            && valid(current)
            && valid(available)
            && !current.contains("{latest}")
            && available.matches("{latest}").count() == 1
    }

    /// ADR-0181. Accept an exact, manifest-declared result for the installed version only.
    pub fn checked_latest(&self, installed: &str, line: &str) -> Option<String> {
        fn triple(s: &str) -> Option<[u32; 3]> {
            let mut pieces = s.split('.');
            let mut result = [0; 3];
            for v in &mut result {
                let piece = pieces.next()?;
                *v = piece.parse().ok()?;
                if v.to_string() != piece {
                    return None;
                }
            }
            pieces.next().is_none().then_some(result)
        }
        let before = triple(installed)?;
        if self.check_current.is_empty() {
            return None;
        }
        if self.check_current.replace("{version}", installed) == line {
            return Some(installed.to_string());
        }
        let template = self.check_available.replace("{version}", installed);
        let (prefix, suffix) = template.split_once("{latest}")?;
        let latest = line.strip_prefix(prefix)?.strip_suffix(suffix)?;
        (triple(latest)? > before).then(|| latest.to_string())
    }

    /// The version in a probe's output: `version_regex`'s first group (or whole match) in it, else its first non-empty line, trimmed
    /// and at most 64 bytes; `None` when there is none.
    pub fn read_version(&self, output: &str) -> Option<String> {
        let found = if self.version_regex.is_empty() {
            output
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())?
                .to_string()
        } else {
            let re = regex::Regex::new(&self.version_regex).ok()?;
            let c = re.captures(output)?;
            c.get(1).or_else(|| c.get(0))?.as_str().trim().to_string()
        };
        let cut: String = found.chars().filter(|c| !c.is_control()).take(64).collect();
        (!cut.is_empty()).then_some(cut)
    }

    fn valid(&self, program: &str) -> bool {
        let argv_ok = |argv: &[String]| {
            argv.first().is_some_and(|p| p == program)
                && argv.len() <= MAX_UPDATE_ARGS
                && argv[1..].iter().all(|a| update_arg_ok(a))
        };
        !program.is_empty()
            && program.len() <= MAX_UPDATE_ARG
            && !program.contains(['/', '\\'])
            && update_arg_ok(program)
            && argv_ok(&self.command)
            && (self.check.is_empty() || argv_ok(&self.check))
            && (self.version.is_empty() || argv_ok(&self.version))
            && self.valid_check_templates()
            && self.version_regex.len() <= MAX_UPDATE_REGEX
            && (self.version_regex.is_empty() || regex::Regex::new(&self.version_regex).is_ok())
    }
}

/// `role` (`person` for the person's, `agent` for the agent's) and its content at `parts` (a string, or parts whose `type` is
/// `text_type` and whose text is at `text`). The person's text can have its own `person_text_type` (engine 15), defaulting to
/// `text_type`. `time`, when set, is the path of the record's RFC 3339 time. A tool that writes its own notices in the person's role
/// (Claude Code: a background task's end, a helper's report, a skill's text) names how to tell them apart (engine 16): with
/// `person_origin` a record of the person's role whose value at its path is there and differs is not the person's (one without the
/// path is, as older versions write none), and with `person_skip_flags` neither is one where any of these paths holds JSON `true`.
/// With `person_result_type` (engine 30) a message of the person's role holding a part of that type (tool output) is not the
/// person's either, whatever text is beside it (WrongStack writes a note of its own beside its tool results, with no origin).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplySpec {
    pub select: UsageSelect,
    pub role: String,
    pub person: String,
    pub agent: String,
    pub parts: String,
    #[serde(default = "reply_text")]
    pub text_type: String,
    pub person_text_type: Option<String>,
    #[serde(default = "reply_text")]
    pub text: String,
    #[serde(default)]
    pub time: String,
    pub person_origin: Option<UsageSelect>,
    #[serde(default)]
    pub person_skip_flags: Vec<String>,
    pub person_result_type: Option<String>,
}

fn reply_text() -> String {
    "text".into()
}

/// The longest path or value a `[reply]` names.
const MAX_REPLY_FIELD: usize = 128;

/// Most `[reply] person_skip_flags`.
const MAX_REPLY_SKIP_FLAGS: usize = 4;

/// Most entries a `[usage.model_map]` may have, and the longest model id on either side of one.
pub const MAX_MODEL_MAP: usize = 256;
pub const MAX_MODEL_ID: usize = 128;

impl UsageSpec {
    /// The catalog's id for a model the agent reported: its `[usage.model_map]` entry, or the id unchanged.
    pub fn catalog_model<'a>(&'a self, reported: &'a str) -> &'a str {
        self.model_map
            .get(reported)
            .map_or(reported, String::as_str)
    }
}

/// Whether `[usage.model_map]` is within its bounds: a reported id is printable text without spaces, and a catalog id is exactly
/// `provider/model`, both parts non-empty.
fn model_map_ok(map: &BTreeMap<String, String>) -> bool {
    let id_ok = |s: &str| {
        !s.is_empty()
            && s.len() <= MAX_MODEL_ID
            && s.chars().all(|c| !c.is_control() && !c.is_whitespace())
    };
    map.len() <= MAX_MODEL_MAP
        && map.iter().all(|(from, to)| {
            id_ok(from)
                && id_ok(to)
                && to
                    .split_once('/')
                    .is_some_and(|(p, m)| !p.is_empty() && !m.is_empty() && !m.contains('/'))
        })
}

/// Most `[[quota.window]]` entries a manifest may list, and the longest JSON path in one.
pub const MAX_QUOTA_WINDOWS: usize = 4;
pub const MAX_QUOTA_PATH: usize = 128;

/// ADR-0091: where one plan window sits in a selected line of the usage file. The three values are read, bounded and labelled by the
/// node (`usage::quota`); the window's name comes from its length in minutes, never from the keys of the file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuotaWindow {
    /// The share of the window used, 0 to 100 (a number; a fraction is rounded). Clamped by the node.
    pub percent: String,
    /// The window's length in minutes (a whole number, 1 or more).
    pub minutes: String,
    /// When the window resets, as a Unix time: seconds, or milliseconds when the value is 100 000 000 000 or more (both are accepted).
    pub resets: String,
}

/// `[quota]` (ADR-0091): which values of a selected `[usage.file]` line say how much of a plan window is used. Only for a kind that has
/// `[usage.file]`; the line's own `select` decides which lines count. Nothing else of the line is read for this. Or, instead of the
/// file mapping, `[quota.command]` (Amendment A): a command the tool offers that prints its windows.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuotaSpec {
    /// Optional path of the line's own time (an RFC 3339 string, as Codex's `timestamp`): when a file is read from its start, the
    /// observation is stamped with it instead of with the time the node read it. Read defensively; never later than now.
    pub at: Option<String>,
    #[serde(default)]
    pub window: Vec<QuotaWindow>,
    /// ADR-0091 Amendment A: the windows are read from this command's output instead (then there is no file mapping).
    #[serde(default)]
    pub command: Option<QuotaCommand>,
}

/// `[login_identity]` (ADR-0156 note 9, t-10725): where the tool's own configuration names the account its default login is, so the
/// node can see that the login changed. The node reads one string at `key` from the JSON file `file` (`{home}/...`, the person's home),
/// keeps only a keyed hash of it on the node and never sends, logs or stores the value itself. A kind without it has no node-side
/// identity for its default login, and every reading of that login stays `mixed`. Older engines ignore the table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginIdentity {
    /// The JSON file, written `{home}/` and a relative path below it (no `..`).
    pub file: String,
    /// The dotted path of the string (or whole number) that names the account.
    pub key: String,
}

/// Longest `[login_identity] file` or `key`.
pub const MAX_LOGIN_IDENTITY_PATH: usize = 128;

/// Most arguments of a `[quota.command]` (its program included).
pub const MAX_QUOTA_COMMAND_ARGS: usize = 16;

/// `[quota.command]` (ADR-0091 Amendment A): the kind's own program with its arguments, run by the node without a shell while an agent
/// of the kind runs (bounded: `agora-node`'s `quota_command`), and where its JSON output gives each window. Every window of the array
/// `select` names is read the same way: its share used (`percent`, 0 to 100, or `remaining_fraction`, 0 to 1), its length (`minutes`,
/// or `window`, a word of the tool's from a fixed list) and its reset time (`resets`: an RFC 3339 time, or a Unix time as in a file).
/// Exactly one of `percent` and `remaining_fraction`, and one of `minutes` and `window`. Nothing else of the output is read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuotaCommand {
    /// The program, which must be the kind's own (`[process] launch`'s first word), and its arguments.
    pub argv: Vec<String>,
    /// The dotted path of the windows' array; a key written `name[]` takes every element of the array there
    /// (`command.data.groups[].buckets[]`).
    pub select: String,
    pub percent: Option<String>,
    pub remaining_fraction: Option<String>,
    pub minutes: Option<String>,
    pub window: Option<String>,
    pub resets: String,
}

/// ADR-0084: most names `[accounts] credential_env` may list, and the longest one.
pub const MAX_CREDENTIAL_ENV: usize = 8;
pub const MAX_CREDENTIAL_NAME: usize = 64;
/// ADR-0162 (b): the most logins a kind reads from a descriptor. A start passes one descriptor (t-6741): when the policy lists more
/// than one of them, one goes on the pipe and the others are set nowhere, so the tool gets exactly one login.
pub const MAX_CREDENTIAL_FD_ENV: usize = 2;

/// `[accounts]` (ADR-0084, ADR-0134).
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Accounts {
    /// ADR-0084: the environment variables the agent reads for its login, the one `agora doctor` suggests first. Only names checked on a
    /// real version of the agent belong here.
    #[serde(default)]
    pub credential_env: Vec<String>,
    /// ADR-0134: the variable that points the agent at its whole configuration folder (its login among it), so an account the owner
    /// made on the node can live in a folder of its own. Only a kind whose real releases were checked to keep everything there gets
    /// it; without it no account can be chosen for the kind.
    #[serde(default)]
    pub config_dir_env: Option<String>,
    /// ADR-0134: the program and arguments that sign the agent in, run by the owner on the node (`agora node account login`).
    #[serde(default)]
    pub login: Vec<String>,
    /// ADR-0134: the program and arguments that say whether it is signed in (exit status 0: yes), run with a time limit.
    #[serde(default)]
    pub status: Vec<String>,
    /// ADR-0149: allow the owner to read the default login from the bounded status command's JSON.
    #[serde(default)]
    pub default_login: Option<DefaultLoginFormat>,
    /// ADR-0162 (b): for a name of `credential_env`, the variable that tells the agent which inherited descriptor to read that login
    /// from. Where the node can pass one, the login goes into a pipe and only this variable (the descriptor's number, no secret) is
    /// set; the name itself is not. At most [`MAX_CREDENTIAL_FD_ENV`]; only variables checked on a real version of the agent.
    #[serde(default)]
    pub credential_fd_env: BTreeMap<String, String>,
    /// t-6741 (engine 44): of the logins in `credential_fd_env`, the one that goes on the pipe when the policy lists more than one (a
    /// start passes one descriptor; the others are set nowhere): the one the tool itself uses when it has several, checked on a real
    /// release. Without it, the first of `credential_fd_env`'s logins in `credential_env`'s order.
    #[serde(default)]
    pub credential_fd_first: Option<String>,
}

impl Accounts {
    /// t-6741: of `listed` (the policy's logins for the kind), the one a start passes on its descriptor: the kind's
    /// `credential_fd_first` when listed, else the first of the kind's own `credential_env` order that is listed and has a descriptor
    /// (never the order the policy lists them in); `None` when none has one.
    pub fn descriptor_login<'a>(&self, listed: &[&'a str]) -> Option<&'a str> {
        let on_fd = |n: &str| self.credential_fd_env.contains_key(n);
        let pick = |name: &str| listed.iter().copied().find(|l| *l == name && on_fd(l));
        self.credential_fd_first
            .as_deref()
            .and_then(pick)
            .or_else(|| self.credential_env.iter().find_map(|n| pick(n)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultLoginFormat {
    ClaudeAuthStatus,
}

/// Names a manifest may not claim as a credential: scrubbing or filling one of them would break every agent (ADR-0084).
const RESERVED_ENV: &[&str] = &[
    "PATH",
    "PATHEXT",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TERM",
    "LANG",
    "PWD",
    "TMPDIR",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "SYSTEMROOT",
    "COMSPEC",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
];

/// ADR-0084: a plain environment variable name that may carry a credential: an ASCII letter or `_`, then letters, digits or `_`,
/// at most [`MAX_CREDENTIAL_NAME`] long, not one the system needs (`PATH`, `HOME`, ...) and not Agora's own (`AGORA_*`).
pub fn credential_name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    first_ok
        && name.len() <= MAX_CREDENTIAL_NAME
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.to_ascii_uppercase().starts_with("AGORA_")
        && !RESERVED_ENV.contains(&name.to_ascii_uppercase().as_str())
        && !windows_device_name(name)
}

/// A name Windows cannot use as a file name, with or without an extension (`CON`, `NUL`, `COM1`, ...): refused on every system, so a
/// store (a folder of files named by the secrets) made on one system works on all.
fn windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(p)
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit() && n != "0")
    })
}

/// An argv the operating system can spawn: a real program followed by arguments without NUL (an empty argument is valid).
fn spawnable_argv(argv: &[String]) -> bool {
    argv.first()
        .is_some_and(|program| !program.trim().is_empty())
        && argv.iter().all(|arg| !arg.contains('\0'))
}

/// Environment entries accepted by `std::process::Command` on every supported platform.
fn spawnable_env(env: &BTreeMap<String, String>) -> bool {
    env.iter().all(|(name, value)| {
        !name.is_empty() && !name.contains(['=', '\0']) && !value.contains('\0')
    })
}

/// A parsed, validated manifest. Sections the engine does not interpret yet (accounts,
/// structured) are accepted and ignored so newer manifests still load.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    pub kind: String,
    pub display_name: String,
    /// ADR-0123: who serves the kind's models (`anthropic`, `openai`, ...: `[a-z0-9-]`, at most 32), shown beside the agent; empty when
    /// the kind can use many providers or the manifest does not say. Older engines ignore it.
    #[serde(default)]
    pub provider: String,
    pub version: String,
    pub min_engine: u32,
    #[serde(default)]
    pub process: Process,
    pub resume: Option<Resume>,
    /// ADR-0060: how the node learns the agent's own session id (older engines ignore it).
    pub session: Option<SessionSpec>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    pub mcp: Option<McpSpec>,
    pub adapter: Option<AdapterSpec>,
    pub structured: Option<Structured>,
    pub usage: Option<UsageSpec>,
    /// ADR-0150: how to read the agent's last reply from its usage file (`min_engine` 14).
    pub reply: Option<ReplySpec>,
    /// What the agent needs beyond its worktree when the node confines agents (ADR-0047). Requests only: the node honours them for
    /// kinds its owner trusts.
    pub sandbox: Option<SandboxNeeds>,
    /// ADR-0057: `[[ready]]` rules that say the input box is empty and waiting, stricter than an `idle` rule (which may also match a
    /// menu's selected row). The node types a helper's first prompt only into a screen these match; a kind without them never has its
    /// first prompt typed for it. Same shape as `[[rules]]`, with `state = "idle"`.
    #[serde(default)]
    pub ready: Vec<Rule>,
    /// ADR-0057: `[[typed]]` rules that say the input box holds typed text and nothing else is on screen (no dialog, no menu); checked
    /// with [`Manifest::input_box`] before the node presses Enter on a helper's first prompt. Same shape, `state = "idle"`, and each
    /// needs a regex to match (its own or one in `all`, #1150).
    #[serde(default)]
    pub typed: Vec<Rule>,
    /// ADR-0057: a regex over `bottom_non_empty_lines(12)` (multi-line) whose first capture group is the input box's text. Enter is pressed
    /// only when it holds exactly the typed prompt (whitespace ignored, so a wrapped line still counts).
    /// Engine 23 also supports named captures for a one-line alternative or for a bordered composer with several rows.
    pub input_box: Option<String>,
    /// The box must get a prompt's text in one write: the node looks right before it, but does not send the first character alone and
    /// wait for it ([`Manifest::takes_in_two`]). For a kind whose box joins the two in some other way (`min_engine` 52).
    #[serde(default)]
    pub one_write: bool,
    /// t-3219: how the input box shows a long text typed into it at once, for a kind that folds one into a placeholder (Claude Code
    /// shows a text of more than 800 UTF-16 code units as `[Pasted text #1]`). Older engines ignore it, and such a text is then never
    /// confirmed in the box: it is left there for the person. See [`Manifest::box_holds`].
    pub paste_fold: Option<PasteFold>,
    /// t-3275: how the input box shows a text taller than it can: scrolled to its last rows, with how many rows are above them in its
    /// top rule (Claude Code: `─── ↑ 4 more ───`, the `❯` row gone). Older engines ignore it, and such a text is then never confirmed
    /// in the box. See [`Manifest::scrolled_box_holds`].
    pub box_scroll: Option<BoxScroll>,
    /// t-6193: the screens that wait for the person before the input box can be used (first-run screens, the tool's own update offer),
    /// and how long the empty box must keep showing before a prompt is typed. Older engines ignore it. See [`Waits`].
    pub waits: Option<Waits>,
    /// ADR-0059: `[[launch.option]]`s, in the order the start window lists them.
    #[serde(default)]
    pub launch: Launch,
    /// #1262: folders in the user's home where the tool's own installer puts its program (`~/.wrongstack/bin`), searched after the
    /// node's `PATH`, which may lack folders a shell's start file adds (a node started from a service or a non-interactive shell). At
    /// most [`MAX_INSTALL_DIRS`], each `~/` and a plain relative path (`min_engine` 13).
    #[serde(default)]
    pub install_dirs: Vec<String>,
    /// ADR-0084: what the agent reads for its login (older engines ignore it).
    pub accounts: Option<Accounts>,
    /// ADR-0091: the plan limits the tool reports in its usage file (`min_engine` 5).
    pub quota: Option<QuotaSpec>,
    /// ADR-0156 note 9 (t-10725): where the file names the account of the tool's default login (older engines ignore it).
    pub login_identity: Option<LoginIdentity>,
    /// ADR-0117 decision 1: the timing gate of screen detection. Older engines ignore it and detect as without it.
    pub detection: Option<DetectionSpec>,
    /// ADR-0117 decision 3: `[[anchor]]` rows found on the live screen, which `[[rules]]` regions read relative to (`min_engine` 9).
    #[serde(default)]
    pub anchor: Vec<Anchor>,
    /// ADR-0118 decision 8: the hooks through which a terminal agent reports its own state. Older engines ignore it.
    pub hooks: Option<HooksSpec>,
    /// ADR-0122 decision 5: how the kind loads a folder of the owner's shared skills. Older engines ignore it, and a kind without it
    /// gets no shared skill.
    pub skills: Option<SkillsSpec>,
    /// ADR-0091 step 4: a status line reporter the node gives the tool, through which it reports its plan limits (`min_engine` 10).
    pub status_line: Option<StatusLineSpec>,
    /// ADR-0154: where the tool keeps its earlier sessions, so the start window can offer one. Older engines ignore it, and a kind
    /// without it offers only a new session.
    pub sessions: Option<SessionsSpec>,
    /// ADR-0166: the kind's own updater (`[update]`). Older engines ignore it, and a kind without it offers no self-update.
    pub update: Option<UpdateSpec>,
    /// ADR-0190: the kind's program can act as a host (`[host]`, `min_engine` 42). A kind without it runs on its screen rules and the
    /// typed wake.
    pub host: Option<HostSpec>,
    /// ADR-0168: the format of the session file the agent's Chat view is read from (`min_engine` 27). Older engines ignore it, and a
    /// kind without it shows no Chat view for a terminal agent.
    pub transcript: Option<TranscriptSpec>,
    /// ADR-0199: how the kind takes an image the person pastes or drops (`[paste]`, `min_engine` 47). A kind without it says nothing, which a
    /// window reads as `none`.
    pub paste: Option<PasteSpec>,
}

/// The values of `[paste] image` (ADR-0199): `path` (the node writes the image to a file and the window types its path into the agent's
/// prompt), `acp` (the image goes to the agent as ACP image content) and `none` (the kind takes no image: nothing is offered).
pub const PASTE_IMAGE_VALUES: [&str; 3] = ["path", "acp", "none"];

/// Longest `[paste] image_prefix`.
pub const MAX_PASTE_PREFIX: usize = 8;

/// ADR-0199 `[paste]`: what a window does with an image for a kind of agent. `image_prefix` is typed before the quoted path (`@` for a
/// tool that reads `@path` as a file reference); it is at most [`MAX_PASTE_PREFIX`] characters of `[A-Za-z0-9@#/._-]`: nothing a shell or a
/// prompt reads as more than a name (the window applies the same rule to what it receives).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasteSpec {
    pub image: String,
    #[serde(default)]
    pub image_prefix: String,
}

/// ADR-0168 `[transcript]`: a terminal agent's conversation is read for its Chat view from the session file its `[usage.file]` binds to
/// the run, telling the person's turns by `[reply]` (both are needed). `format` names the one parser in the node that reads the file's
/// records ([`TRANSCRIPT_FORMATS`]): no code is written per agent, only per file format, and a format this engine does not know refuses
/// the manifest. A later engine that adds a format adds its name here.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TranscriptSpec {
    pub format: String,
}

/// ADR-0168: the session file formats this engine reads, each with the engine that first read it (a manifest naming one needs it).
pub const TRANSCRIPT_FORMATS: &[(&str, u32)] = &[
    ("claude-code.jsonl.v1", 27),
    ("codex.rollout.v1", 28),
    ("wrongstack.jsonl.v1", 29),
];

/// t-6193: the `[paste_fold] placeholder` group that says how many characters the placeholder stands for (Codex:
/// `[Pasted Content 1145 chars]`).
pub const FOLD_COUNT: &str = "chars";

/// t-6193: the longest `[waits] ready_after_ms` a manifest may set.
pub const MAX_READY_AFTER_MS: u32 = 10_000;

/// t-6193 `[waits]`: `[[rules]]` (by id, each a `blocked` rule) that match a screen waiting for the person before the agent's input box can
/// be used: `first_run` for its first-run screens (a sign-in, a color scheme picker, terms), `update` for its own
/// update offer. The node types no prompt while one shows, and says which screen waits ("waits for you on its first-run screen"), never
/// "still starting". `ready_after_ms` is how long the empty box must keep showing before a prompt is typed into it, for a kind that may
/// cover the box with such a screen just after showing it (Codex 0.176's update menu, about 0.3 s after its box).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Waits {
    #[serde(default)]
    pub first_run: Vec<String>,
    #[serde(default)]
    pub update: Vec<String>,
    #[serde(default)]
    pub ready_after_ms: u32,
}

/// t-6193: which kind of screen waits for the person ([`Waits`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitScreen {
    FirstRun,
    Update,
}

impl WaitScreen {
    /// The `reason` an `agent.blocked` carries for it.
    pub fn reason(self) -> &'static str {
        match self {
            Self::FirstRun => "first_run",
            Self::Update => "update",
        }
    }
}

/// The largest `[paste_fold] over` a manifest may set.
pub const MAX_PASTE_FOLD_OVER: usize = 1_000_000;

/// t-3219 `[paste_fold]`: a text longer than `over` UTF-16 code units (a JavaScript string's `length`), typed into the input box at once,
/// shows there as one placeholder instead of the text. `placeholder` is a regex the whole of the box's text (as `input_box` captures it,
/// trimmed) matches when it holds one such placeholder and nothing else. A placeholder with a [`FOLD_COUNT`] group must count exactly the
/// text's characters, and may follow the text's first characters (t-6193, see [`Manifest::box_holds`]).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasteFold {
    pub over: usize,
    pub placeholder: String,
}

/// t-3275 `[box_scroll]`: a box scrolled to the last rows of its text. `marker` is a regex the whole of its top rule matches, whose first
/// capture is the number of rows above the ones shown; the rows follow it, each indented by `indent` spaces, down to a plain rule (`─`
/// only). The box wraps its text at the terminal's width less `inset` columns.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxScroll {
    pub marker: String,
    pub indent: usize,
    pub inset: usize,
}

/// The widest `[box_scroll] indent` and `inset` a manifest may set.
pub const MAX_BOX_SCROLL_COLUMNS: usize = 16;

/// The longest dotted path a `[sessions]` names, the most `title_skip` prefixes and the longest one.
pub const MAX_SESSIONS_PATH: usize = 128;
pub const MAX_SESSIONS_TITLE_SKIP: usize = 4;
pub const MAX_SESSIONS_TITLE_SKIP_BYTES: usize = 64;

/// ADR-0154 `[sessions]`: the files in which the tool keeps its sessions, one per session, one JSON object per line. The node reads only
/// the head of each file: the first line that `select` names (every line when unset) and that has a string at `id` and at `cwd` names
/// the session and the folder it ran in; `time`, when set, is that line's RFC 3339 start time. With `title`, the first message of the
/// person's in the head (by the kind's `[reply]` rules) is the session's title, unless it starts with one of `title_skip` (text the tool
/// writes in the person's role before the person speaks). A picked session is started with `[resume] argv`; with `launch_args` the
/// chosen launch options and settings follow it, as they follow the launch command (only for a tool checked to take them there).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionsSpec {
    /// Starts with `{home}/`, or with `{config_dir}/` and then `config_dir` is set; `*` matches within one path component.
    pub glob: String,
    /// `{home}/...`: the tool's own folder when the agent starts in no account of the node's (ADR-0134); an account's folder replaces it.
    pub config_dir: Option<String>,
    pub select: Option<UsageSelect>,
    pub id: String,
    pub cwd: String,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub title: bool,
    #[serde(default)]
    pub title_skip: Vec<String>,
    #[serde(default)]
    pub launch_args: bool,
    /// Engine 36: the session's id is what follows the last `id_after` in the text at `id`, for a tool whose recorded id is a path such as
    /// `<day>/sess_<id>` while its resume command takes the last part (WrongStack). Unset: the text at `id` as it is. The result still
    /// passes the command-line check ([`MAX_SESSIONS_ID_AFTER`] bytes at most, no NUL).
    #[serde(default)]
    pub id_after: Option<String>,
    /// The file is `<session id>.jsonl` one level below the store.
    #[serde(default)]
    pub id_filename: bool,
    /// Appends instructions to a new conversation. A resumed conversation may keep its original snapshot.
    #[serde(default)]
    pub append_system_prompt: bool,
    /// Engine 54 (ADR-0154 Amendment A): `"document"`, each file is one JSON object (no final newline) whose top-level string members
    /// `id`, `cwd`, `time` and `title_at` name the session, read from its head only; for a chat kind run by the built-in bridge, which
    /// is then started with `--strict-resume`. Unset: one JSON object per line, as above.
    #[serde(default)]
    pub format: Option<String>,
    /// Engine 54, `format = "document"` only: the top-level key whose string is the session's title (the person's first prompt).
    #[serde(default)]
    pub title_at: String,
}

/// `[sessions] format` for one JSON document per session (engine 54).
pub const SESSIONS_DOCUMENT: &str = "document";

impl SessionsSpec {
    /// Whether each session is one JSON document ([`SESSIONS_DOCUMENT`]).
    pub fn document(&self) -> bool {
        self.format.as_deref() == Some(SESSIONS_DOCUMENT)
    }
}

/// The longest `[sessions] id_after`.
pub const MAX_SESSIONS_ID_AFTER: usize = 8;

impl SessionsSpec {
    /// The glob with `{home}` and `{config_dir}` replaced: `config_dir` is the account's folder when the agent starts in one.
    pub fn expanded_glob(&self, home: &str, account_dir: Option<&str>) -> Option<String> {
        if let Some(rest) = self.glob.strip_prefix("{config_dir}/") {
            let dir = match account_dir {
                Some(d) => d.to_string(),
                None => self.config_dir.as_deref()?.replacen("{home}", home, 1),
            };
            return Some(format!("{}/{rest}", dir.trim_end_matches(['/', '\\'])));
        }
        Some(self.glob.replacen("{home}", home, 1))
    }
}

/// Most `[[status_line.window]]` entries, the longest JSON path in one, and the longest window (365 days, in minutes, as `[quota]`).
pub const MAX_STATUS_WINDOWS: usize = 4;
pub const MAX_STATUS_PATH: usize = 128;
pub const MAX_STATUS_MINUTES: u64 = 525_600;

/// `[status_line]` (ADR-0091 step 4, decision 3): the node starts the tool with a settings file it writes that sets the tool's status
/// line command to `agora agent statusline`, which reads the windows below from the JSON the tool gives a status line on standard
/// input and sends only their three numbers to the node, then runs the person's own status line command, if they have one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusLineSpec {
    /// The writer of the settings file ([`HOOK_FORMATS`]); the same file holds the hooks when the kind has `[hooks]` too.
    pub format: String,
    /// The tool's Git Bash override variable. Declaring it enables Windows status-line commands.
    #[serde(default)]
    pub windows_bash_env: Option<String>,
    /// Added to the launch command; holds `{settings_file}`. When the kind has `[hooks]` too, it must say the same as `[hooks] flag`
    /// (with `{hooks_file}`), since one file holds both.
    pub flag: Vec<String>,
    /// Where the person's own settings are, to find the status line command they set: the folder named by this environment variable,
    /// else `config_dir` (`~/` is the home folder), and in it the file `user_settings`. Only this user-level file is read, never a
    /// project's: a project's settings are the repository's, and running a command from them would go around the tool's own trust check.
    pub config_dir_env: Option<String>,
    pub config_dir: Option<String>,
    pub user_settings: Option<String>,
    #[serde(default)]
    pub window: Vec<StatusWindow>,
}

/// One plan window in the status line's input: the paths of its share used (0 to 100) and its reset time (Unix seconds, or
/// milliseconds from 100 000 000 000), and its length in minutes, which names it (300 `five_hour`, 10080 `seven_day`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusWindow {
    pub percent: String,
    pub resets: String,
    pub minutes: u64,
}

/// ADR-0118 decision 8: the writers of a hooks file, one per configuration shape.
pub const HOOK_FORMATS: &[&str] = &["claude_settings_json"];
/// ADR-0118 step 4 (t-2321): the hook formats given as launch arguments, with no file and no `flag` (`min_engine` 19).
pub const HOOK_FLAG_FORMATS: &[&str] = &["codex_config_flags"];
/// The most `[[hooks.event]]` entries, and the longest event name, matcher or session path.
pub const MAX_HOOK_EVENTS: usize = 16;
pub const MAX_HOOK_TEXT: usize = 64;

/// `[hooks] windows_direct` (engine 57, t-19338).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowsDirect {
    /// The product name in the program file's version information.
    pub product: String,
    /// The first version, as [major, minor, patch], whose hooks take `args`.
    pub min_version: [u32; 3],
}

/// `[hooks]` (ADR-0118 decision 8): how the node gives a terminal agent hooks that report its state (`agora agent report`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HooksSpec {
    /// The writer of the per-run hooks file ([`HOOK_FORMATS`]), or the arguments that carry the hooks ([`HOOK_FLAG_FORMATS`]).
    pub format: String,
    /// Added to the launch command; holds `{hooks_file}`. Empty for a format of [`HOOK_FLAG_FORMATS`].
    #[serde(default)]
    pub flag: Vec<String>,
    /// ADR-0118 step 5: the shell the tool runs its hooks in on Windows; without it Windows gets no hooks. Unix ignores it.
    /// `"powershell"` (engine 21, t-2569): hooks given as arguments ([`HOOK_FLAG_FORMATS`]), run in PowerShell when the tool finds one.
    /// `"git_bash"` (engine 26, t-5183): a hooks file ([`HOOK_FORMATS`]) run in the Git Bash the tool finds, which the node finds the
    /// same way as for the status line, so the manifest also needs `[status_line] windows_bash_env`.
    pub windows_shell: Option<String>,
    /// Minimum tool version as [major, minor, patch] for the native PowerShell fallback of a `claude_settings_json` hooks file.
    pub windows_powershell_min_version: Option<[u32; 3]>,
    /// t-19338 (engine 57): the tool whose program says it is this product in at least this version, in its own file on Windows,
    /// starts a hook's program without a shell. Beside `windows_shell = "git_bash"` only; any other program keeps the shell line.
    pub windows_direct: Option<WindowsDirect>,
    /// A dotted path in the hook's standard input JSON that holds the session id.
    pub session: Option<String>,
    /// How long the screen must read another state on every check before it replaces a hook's (1000..=60000).
    #[serde(default = "HooksSpec::default_trust_ms")]
    pub trust_ms: u64,
    #[serde(default)]
    pub event: Vec<HookEvent>,
    /// t-6321 (engine 32): settings the node writes into the per-run file of a `claude_settings_json` kind beside its hooks, each a
    /// name and on or off (Claude Code 2.1.346's `promptSuggestionEnabled = false`: a suggested prompt drawn in the empty box reads as
    /// a person's draft, so no wake could ever be typed). Names of `A-Za-z0-9`, at most [`MAX_HOOK_SETTINGS`], never the file's own
    /// `hooks` or `statusLine`.
    #[serde(default)]
    pub settings: std::collections::BTreeMap<String, bool>,
    /// t-6331 (engine 34, ADR-0175 decision 1): how the agent stands by in its `Stop` hook for its next direct item, up to
    /// `stand_max_s` seconds (the tool's longest hook timeout the node uses, [`MIN_STAND_S`]..=[`MAX_STAND_S`]). Both or neither; it
    /// needs the event whose `mail` is `stop`.
    pub stand: Option<HookStand>,
    pub stand_max_s: Option<u64>,
    /// ADR-0200 layer 1 (engine 49, t-12291): the longest a permission prompt's hook waits for the person's answer from the window, in
    /// seconds ([`MIN_ASK_S`]..=[`MAX_ASK_S`]). Required with an event whose `ask` is `permission`, and only with one.
    pub ask_max_s: Option<u64>,
    /// ADR-0161 Amendment B (engine 55): dotted paths in the hook's standard input JSON that hold the tool's name and the call's id. The
    /// node gives them to the hook's command in the run's environment, so the command line stays the same (Codex asks the person to
    /// review a changed one). `tool` and the events' [`HookEvent::call`] go together; `call` needs `tool`.
    pub tool: Option<String>,
    pub call: Option<String>,
    /// ADR-0161 Amendment B: for a tool that does not say the end of every call: the names whose end it does say,
    /// the only ones shown. Every call that begins then ends the one before it. Absent: each call ends by its own event.
    pub ended_tools: Option<Vec<String>>,
}

/// The most names in [`Hooks::ended_tools`].
pub const MAX_ENDED_TOOLS: usize = 32;

/// t-6331: how a kind's agent stands by in its `Stop` hook ([`HooksSpec::stand`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookStand {
    /// A second `Stop` entry of its own that runs in the background (Claude Code's `async` and `asyncRewake`): the turn ends at once,
    /// and an item wakes the agent. `claude_settings_json` only.
    AsyncRewake,
    /// The `Stop` entry's own report stands by and its timeout is `stand_max_s` (Codex: a stop hook holds the turn until it answers);
    /// an item blocks the stop. `codex_config_flags` only.
    BlockingStop,
}

/// The shortest and longest `[hooks] stand_max_s` (t-6331): the node answers 10 s before it, and holds a stand at most 30 minutes.
pub const MIN_STAND_S: u64 = 60;
pub const MAX_STAND_S: u64 = 1800;

/// The shortest and longest `[hooks] ask_max_s` (ADR-0200 layer 1): Claude Code's default hook timeout is 600 s.
pub const MIN_ASK_S: u64 = 30;
pub const MAX_ASK_S: u64 = 600;

/// The most `[hooks] settings` a manifest may name (t-6321).
pub const MAX_HOOK_SETTINGS: usize = 16;

impl HooksSpec {
    fn default_trust_ms() -> u64 {
        5000
    }
}

/// One `[[hooks.event]]`: the tool's hook event (and matcher) and the state it reports.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookEvent {
    pub name: String,
    pub matcher: Option<String>,
    pub state: HookState,
    /// ADR-0175 decision 1 (engine 33, t-6330): what the node's answer to this event's report says of the run's unread mesh mail. Read
    /// by the node only: the hook's command line is the same with or without it, so a tool that reviews its hooks by their text (Codex)
    /// is not asked again.
    #[serde(default)]
    pub mail: Option<HookMail>,
    /// ADR-0200 layer 1 (engine 49, t-12291): the event's part in answering the tool's permission prompt from the window. Read by the
    /// node only (and by the writer of the hooks file, for the one `permission` event).
    #[serde(default)]
    pub ask: Option<HookAsk>,
    /// ADR-0161 Amendment B (engine 55): the event is before a tool call or after it. Read by the node only.
    #[serde(default)]
    pub call: Option<HookCall>,
}

/// ADR-0161 Amendment B: an event's part in a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookCall {
    /// Before the call (`PreToolUse`).
    Start,
    /// After it (`PostToolUse`).
    End,
}

/// ADR-0200 layer 1: an event's part in a permission prompt answered from the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookAsk {
    /// The tool's permission prompt (Claude Code's `PermissionRequest`): its hook asks the node and waits for the person's answer.
    Permission,
    /// A report of this event ends the run's open question (Claude Code's `PostToolUse` and `Stop`): it was answered at the terminal
    /// or is over.
    End,
}

/// ADR-0175 decision 1: an event's part in telling the agent of its unread mesh mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookMail {
    /// During a turn (`PostToolUse`, `UserPromptSubmit`): the hook's answer adds the node's fixed line to the model's context.
    Context,
    /// At the end of a turn (`Stop`): the hook's answer blocks the stop with the node's fixed line, within the node's bounds.
    Stop,
}

impl HooksSpec {
    /// t-6331: how the kind stands by and for how long, when the manifest says so (both are there, checked at load).
    pub fn stand_route(&self) -> Option<(HookStand, u64)> {
        self.stand.zip(self.stand_max_s)
    }

    /// ADR-0200 layer 1: the ask part of the hook event `name`, if the manifest gives it one (its entries agree, checked at load).
    pub fn ask_of(&self, name: &str) -> Option<HookAsk> {
        self.event
            .iter()
            .find(|e| e.name == name && e.ask.is_some())
            .and_then(|e| e.ask)
    }

    /// ADR-0200 layer 1: the kind's permission event and how long its hook waits, when the manifest has one (checked at load: one
    /// at most, with no matcher, and `ask_max_s` beside it).
    pub fn permission_ask(&self) -> Option<(&HookEvent, u64)> {
        let event = self
            .event
            .iter()
            .find(|e| e.ask == Some(HookAsk::Permission))?;
        Some((event, self.ask_max_s?))
    }

    /// ADR-0175 decision 1: the mail part of the hook event `name`, if the manifest gives it one (its entries agree, checked at load).
    pub fn mail_of(&self, name: &str) -> Option<HookMail> {
        self.event
            .iter()
            .find(|e| e.name == name && e.mail.is_some())
            .and_then(|e| e.mail)
    }

    /// ADR-0161 Amendment B: the part of the hook event `name` in a tool call, if the manifest gives it one (its entries agree, checked
    /// at load).
    pub fn call_of(&self, name: &str) -> Option<HookCall> {
        self.event.iter().find(|e| e.name == name)?.call
    }

    /// ADR-0190 Amendment E: whether the hook event `name` says that a prompt was submitted: the kind's event that says `working` and is
    /// no part of a tool call. Names no event itself: the manifest does.
    pub fn is_prompt(&self, name: &str) -> bool {
        self.event
            .iter()
            .find(|e| e.name == name)
            .is_some_and(|e| e.state == HookState::Working && e.call.is_none())
    }

    /// Whether the end of a call of `tool` is said ([`Self::ended_tools`]).
    pub fn says_end_of(&self, tool: &str) -> bool {
        self.ended_tools
            .as_ref()
            .is_none_or(|names| names.iter().any(|n| n == tool))
    }
}

/// A state a hook may report: never `unknown` (ADR-0118 decision 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookState {
    Working,
    Blocked,
    Idle,
    Done,
}

/// The most `[[anchor]]` tables a manifest may have, and the longest anchor id.
pub const MAX_ANCHORS: usize = 8;
/// G005 (t-570): what a manifest's screen rules may cost, since the node compiles every regex when it loads the manifest and keeps a
/// detector for each agent of the kind. Rules in each of `[[rules]]`, `[[ready]]` and `[[typed]]`; conditions (`all`, `any` and `not`
/// together) in one rule; regexes in the whole manifest (rules, conditions, anchors and `input_box`). Each regex also compiles within
/// `rules::REGEX_SIZE_LIMIT`. The shipped manifests use at most 7, 8 and 5.
pub const MAX_RULES: usize = 64;
pub const MAX_CONDITIONS: usize = 16;
pub const MAX_REGEXES: usize = 32;
pub const MAX_ANCHOR_ID: usize = 32;

/// `[[anchor]]` (ADR-0117 decision 3): a row of the live screen found by `regex`, looked for in the bottom `search` rows (bottom row
/// first), that `below(id)`, `above(id, n)` and `between(id, id)` regions read relative to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    /// `a-z`, `0-9`, `_`; 1 to [`MAX_ANCHOR_ID`].
    pub id: String,
    /// Matched against each row on its own; the rule regex limits apply.
    pub regex: String,
    /// How many rows from the bottom to look at; 1..=200.
    #[serde(default = "Anchor::default_search")]
    pub search: usize,
}

impl Anchor {
    fn default_search() -> usize {
        40
    }
}

/// `[detection]`: how long a screen reading must hold before it changes the state (ADR-0117 decision 1); `0` is "at once".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetectionSpec {
    /// Working -> idle (or done) only after every check for this long read it; 0..=2000.
    #[serde(default)]
    pub idle_confirm_ms: u32,
    /// Blocked -> anything else only after no blocked rule matched for this long (the person's input ends it); 0..=5000.
    #[serde(default)]
    pub blocked_hold_ms: u32,
}

impl DetectionSpec {
    /// The gate's timings.
    pub fn timing(&self) -> crate::gate::Timing {
        crate::gate::Timing {
            idle_confirm: std::time::Duration::from_millis(u64::from(self.idle_confirm_ms)),
            blocked_hold: std::time::Duration::from_millis(u64::from(self.blocked_hold_ms)),
        }
    }
}

/// `[skills]`: how a kind loads a folder of shared skills the node writes under its own data folder, outside the worktree.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillsSpec {
    /// How the folder is laid out for this kind.
    pub layout: SkillsLayout,
    /// A kind started in a terminal: arguments appended at launch when the agent gets any skill; `{skills_dir}` names the folder.
    #[serde(default)]
    pub flag: Vec<String>,
    /// A kind started through an adapter (`[adapter]` or `[structured]`): the variable set to the folder when the agent gets any skill,
    /// one of [`SKILLS_ENV`] with its layout (`min_engine` 17). A kind has one route, the flag or the variable.
    pub env: Option<String>,
}

/// One variable a manifest may name in `[skills] env`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillsEnv {
    pub var: &'static str,
    /// The one layout the tool reads from the folder.
    pub layout: SkillsLayout,
    /// What the variable names below the node's folder: "" the folder itself, else a folder in it.
    pub below: &'static str,
    /// The engine that knows the variable.
    pub min_engine: u32,
}

/// The variables a manifest may name in `[skills] env`. A closed list: a variable that also brings in more than skills is added only once
/// what it reads from the folder was checked.
/// - `OPENCODE_CONFIG_DIR`, the folder itself: opencode-ai 1.19.6 adds `<dir>/skills/<name>/SKILL.md` to the skills from its other sources
///   (probed on 2026-12-04); other folders it reads there (its own `opencode.json`, agents, commands, plugins) the node never writes, and
///   makes sure before every launch that the folder holds nothing but the skills it gave.
/// - `WRONGSTACK_SKILLS_DIRS`, the folder's `skills/` (t-4539): WrongStack 1.8.3 reads `<value>/<name>/SKILL.md` as extra skills, below
///   the person's own and the project's (probed offline on 2026-12-08: `skills list --json` lists the skill as `"source": "extra"`, and
///   the folder above lists none); it reads nothing else there.
pub const SKILLS_ENV: &[SkillsEnv] = &[
    SkillsEnv {
        var: "OPENCODE_CONFIG_DIR",
        layout: SkillsLayout::SkillsFolder,
        below: "",
        min_engine: 17,
    },
    SkillsEnv {
        var: "WRONGSTACK_SKILLS_DIRS",
        layout: SkillsLayout::SkillsFolder,
        below: "skills",
        min_engine: 24,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillsLayout {
    /// A plugin folder: `.claude-plugin/plugin.json` and `skills/<name>/<the skill's files>` (Claude Code's `--plugin-dir`, checked
    /// with `claude plugin validate` on 2.1.332).
    ClaudePlugin,
    /// `skills/<name>/<the skill's files>` and nothing else (opencode's `OPENCODE_CONFIG_DIR`, `min_engine` 17).
    SkillsFolder,
    /// ADR-0122 Amendment B: a plugin in the tool's own plugin cache, `<plugin>/<version>/` holding `.codex-plugin/plugin.json` and
    /// `skills/<name>/<the skill's files>`, enabled only by the agent's own flag, which names it as `{plugin_id}` (Codex's
    /// `-c plugins={"<plugin>@<marketplace>"={enabled=true}}`, checked on codex-cli 0.174.0; `min_engine` 20).
    CodexPluginCache,
}

/// Folders an agent asks to read or write when confined; `~/` stands for the home folder.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct SandboxNeeds {
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default)]
    pub write: Vec<String>,
}

/// A regex matching the whole of a text, not a part of it.
/// t-3275: `text` wrapped greedily at `width` columns on its single spaces, the way Claude Code's box wraps a typed text, or `None` when
/// that is in doubt: a character that is not exactly one column wide, a word wider than `width`, two spaces together, a space at an end.
fn word_wrap(text: &str, width: usize) -> Option<Vec<String>> {
    use unicode_width::UnicodeWidthChar;
    if text.is_empty()
        || text.starts_with(' ')
        || text.ends_with(' ')
        || text.contains("  ")
        || !text.chars().all(|c| c == ' ' || c.width() == Some(1))
    {
        return None;
    }
    let mut rows: Vec<String> = Vec::new();
    let mut row = String::new();
    for word in text.split(' ') {
        let len = word.chars().count();
        if len > width {
            return None;
        }
        if row.is_empty() {
            row.push_str(word);
        } else if row.chars().count() + 1 + len <= width {
            row.push(' ');
            row.push_str(word);
        } else {
            rows.push(std::mem::take(&mut row));
            row.push_str(word);
        }
    }
    rows.push(row);
    Some(rows)
}

fn whole(pattern: &str) -> String {
    format!(r"\A(?:{pattern})\z")
}

/// t-6193: a `[paste_fold]` placeholder after some text of the box (captured first), ending the box.
fn after_text(pattern: &str) -> String {
    format!(r"\A(?s:(.+?))(?:{pattern})\z")
}

fn invalid(field: impl Into<String>) -> ManifestError {
    ManifestError::Invalid {
        field: field.into(),
    }
}

/// A Fluent message id: an ASCII letter, then letters, digits, `-` or `_`.
fn fluent_id(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_alphabetic())
        && c.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && s.len() <= 64
}

/// ADR-0059: argument spellings known to make an agent act without asking (`--dangerously-skip-permissions`,
/// `--dangerously-bypass-approvals-and-sandbox`, any `--dangerously-*`, `--yolo`, `--yolo-plus`, `--yolo-*`).
pub fn skips_permissions_flag(arg: &str) -> bool {
    let a = arg.trim().to_ascii_lowercase();
    a.starts_with("--dangerously-")
        || a == "--yolo"
        || a.starts_with("--yolo-")
        || a.starts_with("--yolo=")
}

/// A launch option id: what a start names and a device signs (comma-joined), so lowercase ASCII, digits and `-` only.
pub fn valid_option_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// ADR-0118 Amendment D: `fork_args` are plain arguments with `{new_session_id}` exactly once: none empty, none with a NUL, no other
/// placeholder (`{session_id}`, `{continue}`) and no other brace, so the only thing filled in is the id the node chose.
fn fork_args_ok(args: &[String]) -> bool {
    let placeholders: usize = args.iter().map(|a| a.matches(NEW_SESSION_ID).count()).sum();
    placeholders == 1
        && args.iter().all(|a| {
            let rest = a.replace(NEW_SESSION_ID, "");
            !a.is_empty() && !a.contains('\0') && !rest.contains(['{', '}'])
        })
}

/// A `[resume] continue` sentence: one plain line that cannot be read as an option or as a placeholder.
fn sentence_ok(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= MAX_CONTINUE_BYTES
        && !text.starts_with('-')
        && !text.contains(['{', '}'])
        && !text.chars().any(char::is_control)
}

impl Resume {
    /// ADR-0060 Amendment A: `continue_argv` and `continue` go together; the sentence is one plain line that cannot be read as an option
    /// or as a placeholder; `continue_argv` carries both placeholders, `{continue}` as an argument of its own. `chat`: the kind has no
    /// terminal and this engine's sentence alone (item 4), so `[resume]` may hold only `continue`.
    fn validate(&self, chat: bool) -> Result<(), ManifestError> {
        let commands = [&self.argv, &self.continue_argv, &self.fresh_argv];
        if chat && commands.iter().all(|c| c.is_empty()) && self.fork_args.is_empty() {
            return match self.continue_text.as_deref() {
                Some(text) if sentence_ok(text) => Ok(()),
                _ => Err(invalid("resume.continue")),
            };
        }
        if !spawnable_argv(&self.argv) || !self.argv.iter().any(|a| a.contains("{session_id}")) {
            return Err(invalid("resume.argv"));
        }
        // ADR-0118 Amendment D: the new id is filled in only in `fork_args`; anywhere else it would reach the tool as written.
        let elsewhere = |argv: &[String]| argv.iter().any(|a| a.contains(NEW_SESSION_ID));
        if elsewhere(&self.argv) || elsewhere(&self.continue_argv) || elsewhere(&self.fresh_argv) {
            return Err(invalid("resume.fork_args"));
        }
        if !self.fork_args.is_empty() && !fork_args_ok(&self.fork_args) {
            return Err(invalid("resume.fork_args"));
        }
        if !self.fresh_argv.is_empty()
            && (self
                .fresh_argv
                .first()
                .is_none_or(|p| p.trim().is_empty() || p.contains(['{', '}']))
                || !self.fresh_argv.iter().any(|a| a.contains("{session_id}"))
                || self.fresh_argv.iter().any(|a| a.contains("{continue}"))
                || self.fresh_argv.iter().any(|a| a.contains('\0')))
        {
            return Err(invalid("resume.fresh_argv"));
        }
        let text = self.continue_text.as_deref();
        match (self.continue_argv.is_empty(), text) {
            (true, None) => return Ok(()),
            (false, Some(_)) => {}
            _ => return Err(invalid("resume.continue")),
        }
        let Some(text) = text else {
            return Err(invalid("resume.continue"));
        };
        if !sentence_ok(text) {
            return Err(invalid("resume.continue"));
        }
        let has = |needle: &str| {
            self.continue_argv
                .iter()
                .filter(|a| a.contains(needle))
                .count()
        };
        let own_argument = self.continue_argv.iter().any(|a| a == "{continue}");
        if !spawnable_argv(&self.continue_argv)
            || has("{session_id}") == 0
            || has("{continue}") != 1
            || !own_argument
        {
            return Err(invalid("resume.continue_argv"));
        }
        Ok(())
    }
}

impl Manifest {
    /// ADR-0091 Amendment B: the program the kind starts for its agents, the only one a `[quota.command]` may run: the first word of
    /// `[process] launch` (a terminal kind), else of `[structured] acp.argv`, else of `[adapter] command`.
    pub fn own_program(&self) -> Option<&str> {
        self.process
            .launch
            .first()
            .or_else(|| self.structured.as_ref()?.acp.as_ref()?.argv.first())
            .or_else(|| self.adapter.as_ref()?.command.first())
            .map(String::as_str)
    }

    /// Whether `text` may reach the box in two writes, its first characters and then the rest: not when the kind says
    /// [`Manifest::one_write`], and not when it folds a text that long
    /// into a placeholder that does not count its characters, because [`Self::box_holds`] takes no text beside such a one.
    pub fn takes_in_two(&self, text: &str) -> bool {
        if self.one_write {
            return false;
        }
        let Some(fold) = &self.paste_fold else {
            return true;
        };
        text.encode_utf16().count() <= fold.over
            || crate::rules::compile(&whole(&fold.placeholder))
                .is_ok_and(|r| r.capture_names().any(|n| n == Some(FOLD_COUNT)))
    }

    /// ADR-0057: whether the input box, as `input_box` captured it (`got`), holds `text` that the node typed into it at once: exactly that
    /// text, whitespace ignored (a wrapped line still counts), or (t-3219) for a text longer than the kind's `[paste_fold] over`, the
    /// kind's one placeholder for it and nothing else. A shorter text never stands behind a placeholder, so one there is someone else's.
    /// t-6193: a placeholder that counts the characters it stands for (a [`FOLD_COUNT`] group, Codex's `[Pasted Content 1145 chars]`)
    /// holds the text only when it counts all of them. It may also follow the text's first characters, which reached the box before the
    /// program took the rest for a paste (`This is a fi[Pasted Content 1133 chars]`): then those characters and the count make the text.
    pub fn box_holds(&self, got: &str, text: &str) -> bool {
        let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let needle = squash(text);
        if needle.is_empty() {
            return false;
        }
        if squash(got) == needle {
            return true;
        }
        let Some(fold) = &self.paste_fold else {
            return false;
        };
        if text.encode_utf16().count() <= fold.over {
            return false;
        }
        let got = got.trim();
        let Ok(alone) = crate::rules::compile(&whole(&fold.placeholder)) else {
            return false;
        };
        if !alone.capture_names().any(|n| n == Some(FOLD_COUNT)) {
            return alone.is_match(got);
        }
        let total = text.chars().count();
        let count = |caps: &regex::Captures<'_>| {
            caps.name(FOLD_COUNT)
                .and_then(|m| m.as_str().parse::<usize>().ok())
        };
        if let Some(caps) = alone.captures(got) {
            return count(&caps) == Some(total);
        }
        let Ok(after) = crate::rules::compile(&after_text(&fold.placeholder)) else {
            return false;
        };
        // The node types a line break as a space: the box shows the text's start as it was typed.
        let typed = text.replace(['\n', '\t'], " ");
        after.captures(got).is_some_and(|caps| {
            let shown = caps.get(1).map_or("", |m| m.as_str());
            typed.starts_with(shown)
                && count(&caps).is_some_and(|n| shown.chars().count().checked_add(n) == Some(total))
        })
    }

    /// t-6193: which screen waits for the person when the rule `rule_id` decided the state (`[waits]`), if any.
    pub fn waits_for(&self, rule_id: &str) -> Option<WaitScreen> {
        let waits = self.waits.as_ref()?;
        if waits.first_run.iter().any(|id| id == rule_id) {
            Some(WaitScreen::FirstRun)
        } else if waits.update.iter().any(|id| id == rule_id) {
            Some(WaitScreen::Update)
        } else {
            None
        }
    }

    /// t-3275: the bottom-most scrolled box (`[box_scroll]`) in `screen`, the startup check's deep read of the live bottom: the byte offset
    /// of its top rule in `screen`, the rows it says are above, and the rows it shows (without their indent and trailing blanks). `None`
    /// without `[box_scroll]`, or when the bottom-most box rule is not such a box (a box after it, a row not indented, no plain rule).
    pub fn scrolled_box<'a>(&self, screen: &'a str) -> Option<(usize, usize, Vec<&'a str>)> {
        let scroll = self.box_scroll.as_ref()?;
        let marker = crate::rules::compile(&whole(&scroll.marker)).ok()?;
        let plain = |line: &str| line.chars().count() >= 20 && line.chars().all(|c| c == '─');
        let mut lines = Vec::new();
        let mut at = 0;
        for line in screen.split('\n') {
            lines.push((at, line));
            at += line.len() + 1;
        }
        // The lowest scrolled box's marker, and the plain rule that closes it.
        let top = lines.iter().rposition(|(_, l)| marker.is_match(l))?;
        let bottom = top + 1 + lines[top + 1..].iter().position(|(_, l)| plain(l))?;
        // Nothing below the box's closing rule may open another box: the box read is the bottom-most one.
        if lines[bottom + 1..]
            .iter()
            .any(|(_, l)| plain(l) || marker.is_match(l))
        {
            return None;
        }
        let above = marker
            .captures(lines[top].1)?
            .get(1)?
            .as_str()
            .parse::<usize>()
            .ok()?;
        let indent = " ".repeat(scroll.indent);
        let shown = lines[top + 1..bottom]
            .iter()
            .map(|(_, l)| l.strip_prefix(indent.as_str()).map(str::trim_end))
            .collect::<Option<Vec<_>>>()?;
        Some((lines[top].0, above, shown))
    }

    /// t-3275: whether a scrolled box ([`Self::scrolled_box`]) holds `text` typed at once on a terminal `cols` wide: the rows it shows are
    /// exactly the last rows of the node's own word wrap of `text` (line breaks and tabs typed as spaces) at `cols` less `inset`, and the
    /// rows it says are above are exactly the rest. A text whose wrap is in any doubt (a character not one column wide, a word wider than
    /// the box, two spaces together, a space at an end) is never held: it stays in the box for the person, as before.
    pub fn scrolled_box_holds(&self, above: usize, shown: &[&str], text: &str, cols: u16) -> bool {
        let Some(scroll) = &self.box_scroll else {
            return false;
        };
        let Some(width) = usize::from(cols)
            .checked_sub(scroll.inset)
            .filter(|w| *w > 0)
        else {
            return false;
        };
        let Some(rows) = word_wrap(&text.replace(['\n', '\t'], " "), width) else {
            return false;
        };
        // `above` is the screen's own digits (a marker such as `↑ 12 more`), so a huge one must be refused, not added to
        // `shown.len()` unchecked (that panics on overflow in debug, and can wrap onto a bad slice in release).
        above > 0
            && !shown.is_empty()
            && above.checked_add(shown.len()) == Some(rows.len())
            && rows[above..].iter().zip(shown).all(|(row, got)| row == got)
    }

    /// ADR-0094: the program names a plain terminal's foreground program is matched against for this kind: its `[process] names`, or,
    /// when it lists none, the program of its ACP launch (`[structured] acp argv[0]`) when that is a plain file name and not a shell,
    /// interpreter or package runner (a kind converted from the ACP registry runs its own binary there, `goose`, `kimi`; one launched
    /// with `npx` or `uvx` runs as the runtime and has no name of its own). The registry's generated manifests then need no change.
    pub fn program_names(&self) -> Vec<String> {
        if !self.process.names.is_empty() {
            return self.process.names.clone();
        }
        self.structured
            .as_ref()
            .and_then(|s| s.acp.as_ref())
            .and_then(|a| a.argv.first())
            .filter(|p| {
                foreground_names(std::slice::from_ref(*p))
                    && !crate::registry_convert::forbidden_executable(p)
            })
            .map(|p| vec![p.clone()])
            .unwrap_or_default()
    }

    /// ADR-0134 (t-6641, engine 43): a `[usage.file]` or `[session.file]` glob as one run of this kind sees it. A leading
    /// `{config_dir}` is the folder the run was started in (`account_dir`: its account's, which `[accounts] config_dir_env` pointed it
    /// at), else the kind's `[sessions] config_dir`, which keeps `{home}` for the reader to put in. Any other glob is as written.
    pub fn run_glob(&self, glob: &str, account_dir: Option<&str>) -> String {
        let Some(rest) = glob.strip_prefix("{config_dir}/") else {
            return glob.to_string();
        };
        let dir = match account_dir {
            Some(dir) => dir,
            None => match self.sessions.as_ref().and_then(|s| s.config_dir.as_deref()) {
                Some(dir) => dir,
                None => return glob.to_string(),
            },
        };
        format!("{}/{rest}", dir.trim_end_matches(['/', '\\']))
    }

    /// ADR-0134 (t-6641): whether `glob` (a `[usage.file]` or `[session.file]` glob) may start as it does: with `{home}/`, or from
    /// engine 43 with `{config_dir}/` when the kind says its ordinary folder (`[sessions] config_dir`).
    fn file_glob_start_ok(&self, glob: &str) -> bool {
        // Only at the start: anywhere else it would be put in nowhere.
        let rest = glob.strip_prefix("{config_dir}/").unwrap_or(glob);
        !rest.contains("{config_dir}")
            && (glob.starts_with("{home}/")
                || (glob.starts_with("{config_dir}/")
                    && self.min_engine >= 43
                    && self
                        .sessions
                        .as_ref()
                        .and_then(|s| s.config_dir.as_deref())
                        .is_some()))
    }

    /// ADR-0149: the configuration variable the opted-in CLI uses for its ordinary login.
    pub fn default_login_config_env(&self) -> Option<&str> {
        self.accounts
            .as_ref()
            .and_then(|a| a.config_dir_env.as_deref())
            .or_else(|| {
                self.status_line
                    .as_ref()
                    .and_then(|line| line.config_dir_env.as_deref())
            })
    }

    /// ADR-0059: the declared option with this id.
    pub fn launch_option(&self, id: &str) -> Option<&LaunchOption> {
        self.launch.option.iter().find(|o| o.id == id)
    }

    /// ADR-0066: the declared setting with this id.
    pub fn launch_setting(&self, id: &str) -> Option<&LaunchSetting> {
        self.launch.setting.iter().find(|s| s.id == id)
    }

    /// What drives this kind without a terminal, as an adapter command: its own `[adapter]`, or the ACP bridge (`bridge` is the
    /// program that runs `acp-bridge`, the `agora` binary) around `[structured] acp`. `None` for a kind that runs in a terminal.
    pub fn driver(&self, bridge: &std::path::Path) -> Option<AdapterSpec> {
        if let Some(a) = &self.adapter {
            return Some(a.clone());
        }
        let acp = self.structured.as_ref()?.acp.as_ref()?;
        let mut command = vec![
            bridge.to_string_lossy().into_owned(),
            "acp-bridge".to_string(),
        ];
        // ADR-0154 Amendment A: a kind whose sessions a person may pick resumes one by loading it or not at all.
        if self.sessions.as_ref().is_some_and(SessionsSpec::document) {
            command.push(crate::acp::STRICT_RESUME_FLAG.to_string());
        }
        command.push("--".to_string());
        command.extend(acp.argv.iter().cloned());
        Some(AdapterSpec {
            command,
            env: acp.env.clone(),
        })
    }

    /// #1262: the kind's `install_dirs` under `home`, in order. Each was checked at load ([`install_dir_ok`]): `~/` and plain path
    /// components, so none leaves `home`.
    pub fn install_dirs_in(&self, home: &std::path::Path) -> Vec<std::path::PathBuf> {
        self.install_dirs
            .iter()
            .filter_map(|d| d.strip_prefix("~/"))
            .map(|rest| home.join(rest))
            .collect()
    }

    pub fn parse(src: &str) -> Result<Self, ManifestError> {
        // A manifest for a newer engine may use a value this one cannot read (a new layout): its `min_engine` is read first, so it is
        // refused as too new rather than as malformed.
        #[derive(Deserialize)]
        struct Head {
            min_engine: u32,
        }
        if let Ok(head) = toml::from_str::<Head>(src) {
            if head.min_engine > ENGINE_VERSION {
                return Err(ManifestError::EngineTooOld {
                    required: head.min_engine,
                    supported: ENGINE_VERSION,
                });
            }
        }
        let m: Self = toml::from_str(src).map_err(|e| ManifestError::Parse(e.to_string()))?;
        m.validate()?;
        Ok(m)
    }

    /// M8.4: whether an adapter launch of this kind already sets `var` apart from the node's skills folder, so the folder's value would
    /// not be the only one: one of the manifest's own variables (its adapter's or ACP command's environment, a secret it reads, its
    /// account folder's variable, a login's descriptor variable), or one the node passes or sets for every adapter (what an adapter inherits, the temporary folder,
    /// the launch's Git configuration, the node's own).
    fn skills_env_taken(&self, var: &str) -> bool {
        let upper = var.to_ascii_uppercase();
        let node = crate::host::inheritable(var, false)
            || crate::host::inheritable(var, true)
            || upper.starts_with("GIT_")
            || upper.starts_with("AGORA_");
        let mut own = self
            .adapter
            .iter()
            .flat_map(|a| a.env.keys())
            .chain(
                self.structured
                    .iter()
                    .flat_map(|s| s.acp.iter())
                    .flat_map(|a| a.env.keys()),
            )
            .chain(self.accounts.iter().flat_map(|a| {
                a.credential_env
                    .iter()
                    .chain(a.config_dir_env.iter())
                    .chain(a.credential_fd_env.values())
            }));
        node || own.any(|n| n.eq_ignore_ascii_case(var))
    }

    fn validate(&self) -> Result<(), ManifestError> {
        if self.min_engine > ENGINE_VERSION {
            return Err(ManifestError::EngineTooOld {
                required: self.min_engine,
                supported: ENGINE_VERSION,
            });
        }
        let mut kind_chars = self.kind.chars();
        let kind_ok = kind_chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && self.kind.len() <= MAX_KIND_BYTES
            && kind_chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !kind_ok {
            return Err(invalid("kind"));
        }
        if self.one_write && self.min_engine < 52 {
            return Err(invalid("one_write"));
        }
        if !self.install_dirs.is_empty()
            && (self.min_engine < 13
                || self.install_dirs.len() > MAX_INSTALL_DIRS
                || !self.install_dirs.iter().all(|d| install_dir_ok(d)))
        {
            return Err(invalid("install_dirs"));
        }
        if self.min_engine == 0 {
            return Err(invalid("min_engine"));
        }
        if let Some(r) = &self.reply {
            let fields = [
                &r.select.path,
                &r.select.equals,
                &r.role,
                &r.person,
                &r.agent,
                &r.parts,
                &r.text_type,
                &r.text,
            ];
            let has_file = self.usage.as_ref().is_some_and(|u| u.file.is_some());
            if self.min_engine < 14
                || !has_file
                || fields
                    .iter()
                    .any(|f| f.is_empty() || f.len() > MAX_REPLY_FIELD)
                || r.person_text_type.as_ref().is_some_and(|part_type| {
                    self.min_engine < 15
                        || part_type.is_empty()
                        || part_type.len() > MAX_REPLY_FIELD
                })
                || ((r.person_origin.is_some() || !r.person_skip_flags.is_empty())
                    && self.min_engine < 16)
                || r.person_origin.as_ref().is_some_and(|o| {
                    [&o.path, &o.equals]
                        .iter()
                        .any(|f| f.is_empty() || f.len() > MAX_REPLY_FIELD)
                })
                || r.person_result_type.as_ref().is_some_and(|part_type| {
                    self.min_engine < 30
                        || part_type.is_empty()
                        || part_type.len() > MAX_REPLY_FIELD
                })
                || r.person_skip_flags.len() > MAX_REPLY_SKIP_FLAGS
                || r.person_skip_flags
                    .iter()
                    .any(|f| f.is_empty() || f.len() > MAX_REPLY_FIELD)
                || r.time.len() > MAX_REPLY_FIELD
                || r.person == r.agent
            {
                return Err(invalid("reply"));
            }
        }
        if let Some(t) = &self.transcript {
            let needs = TRANSCRIPT_FORMATS
                .iter()
                .find(|(name, _)| *name == t.format)
                .map(|(_, engine)| *engine);
            if !needs.is_some_and(|engine| self.min_engine >= engine)
                || !self.usage.as_ref().is_some_and(|u| u.file.is_some())
                || self.reply.is_none()
            {
                return Err(invalid("transcript"));
            }
        }
        // ADR-0199: `[paste]` names one of the three ways an image reaches the kind; the prefix is at most 8 characters of `[A-Za-z0-9@#/._-]`;
        // an engine before 47 cannot name it.
        if let Some(p) = &self.paste {
            if self.min_engine < 47
                || !PASTE_IMAGE_VALUES.contains(&p.image.as_str())
                || p.image_prefix.len() > MAX_PASTE_PREFIX
                || !p
                    .image_prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@#/._-".contains(&b))
                || (p.image != "path" && !p.image_prefix.is_empty())
            {
                return Err(invalid("paste"));
            }
        }
        if let Some(u) = &self.update {
            let program = self
                .process
                .launch
                .first()
                .map(String::as_str)
                .unwrap_or("");
            if !u.valid(program) || (!u.check_current.is_empty() && self.min_engine < 39) {
                return Err(invalid("update"));
            }
        }
        // ADR-0190: an engine that does not know `[host]` refuses the manifest by its `min_engine`, so none half-reads it.
        if let Some(h) = &self.host {
            if !h.valid()
                || self.min_engine < 42
                || (h.features_path.is_some() && self.min_engine < 46)
                || (h.answers.is_some() && self.min_engine < 51)
            {
                return Err(invalid("host"));
            }
        }
        if let Some(d) = &self.detection {
            // A hold without a confirm would let a frame caught mid-redraw after a key make a blocked agent idle at once (agora-ac's
            // read of 3d29c44b): a kind that holds blocked also confirms rest.
            if d.idle_confirm_ms > 2000
                || d.blocked_hold_ms > 5000
                || (d.blocked_hold_ms > 0 && d.idle_confirm_ms == 0)
            {
                return Err(invalid("detection"));
            }
        }
        if let Some(sk) = &self.skills {
            // One route per kind: a terminal kind's flag, an adapter kind's variable.
            let adapter = self.adapter.is_some() || self.structured.is_some();
            match &sk.env {
                None => {
                    // The plugin cache layout names its plugin, never a folder; every other layout names its folder, never a plugin.
                    let (names, never) = if sk.layout == SkillsLayout::CodexPluginCache {
                        ("{plugin_id}", "{skills_dir}")
                    } else {
                        ("{skills_dir}", "{plugin_id}")
                    };
                    if adapter
                        || !sk.flag.iter().any(|a| a.contains(names))
                        || sk.flag.iter().any(|a| a.contains(never))
                        || sk.flag.iter().any(|a| a.contains('\0'))
                    {
                        return Err(invalid("skills.flag"));
                    }
                }
                Some(var) => {
                    let listed = SKILLS_ENV
                        .iter()
                        .find(|e| e.var == var.as_str() && e.layout == sk.layout);
                    if !adapter
                        || !sk.flag.is_empty()
                        || listed.is_none_or(|e| self.min_engine < e.min_engine)
                        || self.skills_env_taken(var)
                    {
                        return Err(invalid("skills.env"));
                    }
                }
            }
            if (sk.env.is_some() || sk.layout == SkillsLayout::SkillsFolder) && self.min_engine < 17
            {
                return Err(invalid("skills.env"));
            }
            if sk.layout == SkillsLayout::CodexPluginCache && self.min_engine < 20 {
                return Err(invalid("skills.layout"));
            }
        }
        if self.provider.len() > 32
            || !self
                .provider
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(invalid("provider"));
        }
        if self.display_name.trim().is_empty()
            || self
                .display_name
                .chars()
                .any(|c| c.is_control() || agora_core::text::is_hidden(c))
        {
            return Err(invalid("display_name"));
        }
        let structured =
            self.adapter.is_some() || self.structured.as_ref().is_some_and(|s| s.acp.is_some());
        if self.process.end_own_scope.is_some() && self.min_engine < 48 {
            return Err(invalid("process.end_own_scope"));
        }
        if self.process.launch.is_empty() && !structured {
            return Err(invalid("process.launch"));
        }
        if !self.process.launch.is_empty() && !spawnable_argv(&self.process.launch) {
            return Err(invalid("process.launch"));
        }
        if !spawnable_env(&self.process.env) {
            return Err(invalid("process.env"));
        }
        if !foreground_names(&self.process.names) {
            return Err(invalid("process.names"));
        }
        if let Some(r) = &self.resume {
            let acp = self.structured.as_ref().is_some_and(|s| s.acp.is_some());
            r.validate(acp && self.process.launch.is_empty() && self.min_engine >= 53)?;
            if !r.fork_args.is_empty() && self.min_engine < 41 {
                return Err(invalid("resume.fork_args"));
            }
        }
        if let Some(a) = &self.accounts {
            let mut seen = HashSet::new();
            let ok = (a.credential_env.is_empty() || self.min_engine >= 4)
                && a.credential_env.len() <= MAX_CREDENTIAL_ENV
                && a.credential_env
                    .iter()
                    .all(|n| credential_name_ok(n) && seen.insert(n.to_ascii_uppercase()));
            if !ok {
                return Err(invalid("accounts.credential_env"));
            }
            // ADR-0162 (b): each key a declared login name, each value a plain variable name that names no login or folder, each once.
            // Not for a kind an adapter starts (`[adapter]`, `[structured] acp`): the adapter does not hand an inherited descriptor
            // on to the agent it starts (t-5253, measured), so its login stays in the environment.
            let mut fds = HashSet::new();
            let by_adapter =
                self.adapter.is_some() || self.structured.as_ref().is_some_and(|s| s.acp.is_some());
            let fd_ok = a.credential_fd_env.is_empty()
                || (self.min_engine >= 25
                    && !by_adapter
                    && (a.credential_fd_env.len() <= 1
                        || (self.min_engine >= 44
                            && a.credential_fd_env.len() <= MAX_CREDENTIAL_FD_ENV))
                    && a.credential_fd_env.iter().all(|(name, var)| {
                        a.credential_env.contains(name)
                            && credential_name_ok(var)
                            && !a.credential_env.iter().any(|c| c.eq_ignore_ascii_case(var))
                            && !a
                                .config_dir_env
                                .as_deref()
                                .is_some_and(|d| d.eq_ignore_ascii_case(var))
                            && fds.insert(var.to_ascii_uppercase())
                    }));
            if !fd_ok {
                return Err(invalid("accounts.credential_fd_env"));
            }
            // t-6741: the preferred login is one of the kind's descriptor logins, from engine 44.
            if a.credential_fd_first
                .as_ref()
                .is_some_and(|f| self.min_engine < 44 || !a.credential_fd_env.contains_key(f))
            {
                return Err(invalid("accounts.credential_fd_first"));
            }
            // ADR-0134: one plain variable name, not reserved and not one of the kind's credential names (which are scrubbed).
            if a.config_dir_env.as_deref().is_some_and(|n| {
                !credential_name_ok(n) || a.credential_env.iter().any(|c| c.eq_ignore_ascii_case(n))
            }) {
                return Err(invalid("accounts.config_dir_env"));
            }
            if (!a.login.is_empty() && !spawnable_argv(&a.login))
                || (!a.status.is_empty() && !spawnable_argv(&a.status))
            {
                return Err(invalid("accounts.login"));
            }
            if a.default_login.is_some()
                && (self.min_engine < 12
                    || !self.default_login_config_env().is_some_and(|name| {
                        credential_name_ok(name)
                            && !a
                                .credential_env
                                .iter()
                                .any(|c| c.eq_ignore_ascii_case(name))
                    })
                    || !self
                        .process
                        .launch
                        .first()
                        .is_some_and(|p| a.status.first() == Some(p)))
            {
                return Err(invalid("accounts.default_login"));
            }
        }
        if self
            .adapter
            .as_ref()
            .is_some_and(|a| !spawnable_argv(&a.command))
        {
            return Err(invalid("adapter.command"));
        }
        if self
            .adapter
            .as_ref()
            .is_some_and(|a| !spawnable_env(&a.env))
        {
            return Err(invalid("adapter.env"));
        }
        if self
            .structured
            .as_ref()
            .and_then(|s| s.acp.as_ref())
            .is_some_and(|a| !spawnable_argv(&a.argv))
        {
            return Err(invalid("structured.acp.argv"));
        }
        if self
            .structured
            .as_ref()
            .and_then(|s| s.acp.as_ref())
            .is_some_and(|a| !spawnable_env(&a.env))
        {
            return Err(invalid("structured.acp.env"));
        }
        if let Some(u) = self.usage.as_ref().and_then(|u| u.file.as_ref()) {
            let paths_ok = [&u.cwd, &u.model, &u.input, &u.output]
                .into_iter()
                .chain(u.cache_read.iter())
                .chain(u.cache_write.iter())
                .chain(u.dedupe.iter())
                .chain(u.session.iter())
                .chain(u.copy.iter())
                .chain(u.select.iter().map(|s| &s.path))
                .all(|p| !p.is_empty());
            // Engine 50 (t-12333): an older node refuses the keys (`deny_unknown_fields`), so a manifest that uses them says so.
            if (u.session.is_some() || u.copy.is_some()) && self.min_engine < 50 {
                return Err(invalid("usage.file"));
            }
            let glob_ok = self.file_glob_start_ok(&u.glob)
                && !u.glob.split(['/', '\\']).any(|c| c == "..")
                && !u.glob.contains('\0');
            if !paths_ok || !glob_ok || u.format.as_deref().is_some_and(|f| f != "jsonl") {
                return Err(invalid("usage.file"));
            }
        }
        if self
            .usage
            .as_ref()
            .is_some_and(|u| !model_map_ok(&u.model_map))
        {
            return Err(invalid("usage.model_map"));
        }
        if self
            .structured
            .as_ref()
            .is_some_and(|s| s.allow_always.is_some())
            && self.min_engine < 6
        {
            return Err(invalid("structured.allow_always"));
        }
        if let Some(q) = &self.quota {
            let path_ok = |p: &String| {
                !p.is_empty()
                    && p.len() <= MAX_QUOTA_PATH
                    && !p.contains('\0')
                    && p.split('.').all(|k| !k.is_empty())
            };
            let ok = match &q.command {
                None => {
                    self.min_engine >= 5
                        && self.usage.as_ref().is_some_and(|u| u.file.is_some())
                        && !q.window.is_empty()
                        && q.window.len() <= MAX_QUOTA_WINDOWS
                        && q.at.as_ref().is_none_or(path_ok)
                        && q.window
                            .iter()
                            .all(|w| [&w.percent, &w.minutes, &w.resets].into_iter().all(path_ok))
                }
                // ADR-0091 Amendment A: a command instead of the file mapping, run as the kind's own program only.
                Some(c) => {
                    let select_ok = path_ok(&c.select)
                        && c.select.split('.').all(|k| {
                            let key = k.strip_suffix("[]").unwrap_or(k);
                            !key.is_empty() && !key.contains(['[', ']'])
                        });
                    let one_of = |a: &Option<String>, b: &Option<String>| match (a, b) {
                        (Some(p), None) | (None, Some(p)) => path_ok(p),
                        _ => false,
                    };
                    self.min_engine >= 35
                        && q.window.is_empty()
                        && q.at.is_none()
                        && !c.argv.is_empty()
                        && c.argv.len() <= MAX_QUOTA_COMMAND_ARGS
                        && c.argv.iter().all(|a| !a.is_empty() && !a.contains('\0'))
                        && self
                            .own_program()
                            .is_some_and(|p| c.argv.first().map(String::as_str) == Some(p))
                        && select_ok
                        && one_of(&c.percent, &c.remaining_fraction)
                        && one_of(&c.minutes, &c.window)
                        && path_ok(&c.resets)
                }
            };
            if !ok {
                return Err(invalid("quota"));
            }
        }
        if let Some(l) = &self.login_identity {
            let key_ok = !l.key.is_empty()
                && l.key.len() <= MAX_LOGIN_IDENTITY_PATH
                && !l.key.contains('\0')
                && l.key.split('.').all(|k| !k.is_empty());
            let file_ok = l.file.len() <= MAX_LOGIN_IDENTITY_PATH
                && !l.file.contains('\0')
                && l.file.strip_prefix("{home}/").is_some_and(|rest| {
                    !rest.is_empty()
                        && !rest.contains('\\')
                        && rest
                            .split('/')
                            .all(|c| !c.is_empty() && c != "." && c != "..")
                });
            if !(key_ok && file_ok) {
                return Err(invalid("login_identity"));
            }
        }
        if let Some(m) = &self.mcp {
            let ok = match m.method {
                McpMethod::ConfigFile => m
                    .path
                    .as_deref()
                    .is_some_and(|p| !p.is_empty() && !p.contains('\0')),
                McpMethod::CliFlag => {
                    m.path
                        .as_deref()
                        .is_none_or(|p| !p.is_empty() && !p.contains('\0'))
                        && !m.flag.is_empty()
                        && m.flag.iter().all(|arg| !arg.contains('\0'))
                }
                McpMethod::Env => !m.env.is_empty(),
            };
            // ADR-0122 decision 5: per-server flags name the server, need engine 11, and replace the shared servers' file (one way).
            let per_server = !m.server_flag.is_empty() || !m.server_url_flag.is_empty();
            let named =
                |f: &[String]| f.is_empty() || f.iter().any(|a| a.contains("{server_name}"));
            if per_server
                && (self.min_engine < 11
                    || !m.shared_flag.is_empty()
                    || m.server_flag.is_empty()
                    || !named(&m.server_flag)
                    || !named(&m.server_url_flag)
                    || m.server_flag
                        .iter()
                        .chain(&m.server_url_flag)
                        .any(|a| a.contains('\0')))
            {
                return Err(invalid("mcp.server_flag"));
            }
            // ADR-0122 Amendment C: one file for the mesh server and the shared servers, so the flag must name that file and no
            // other way of giving shared servers may be declared beside it.
            if m.shared_in_config
                && (self.min_engine < 22
                    || m.method != McpMethod::CliFlag
                    || m.format.as_deref() != Some("json")
                    || m.path.is_none()
                    || !m.flag.iter().any(|a| a.contains("{config_file}"))
                    || per_server
                    || !m.shared_flag.is_empty())
            {
                return Err(invalid("mcp.shared_in_config"));
            }
            // ADR-0213: one tool a rule, spelled out; a rule for a whole server or a pattern is never written.
            if let Some(rule) = &m.unasked_rule {
                // Named by the node's own server, so a manifest cannot let another server's tool of the same name go unasked.
                let rest = rule.strip_suffix("{tool}").unwrap_or_default();
                if self.min_engine < 56
                    || !rest
                        .trim_end_matches('_')
                        .strip_suffix(crate::inject::MESH_SERVER)
                        .is_some_and(|before| before.is_empty() || before.ends_with("__"))
                    || !rest
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
                    || self
                        .hooks
                        .as_ref()
                        .is_none_or(|h| h.format != "claude_settings_json")
                {
                    return Err(invalid("mcp.unasked_rule"));
                }
            }
            if !ok
                || !m.shared_flag.iter().all(|arg| !arg.contains('\0'))
                || !spawnable_env(&m.env)
                || m.format.as_deref().is_some_and(|f| f != "json")
            {
                return Err(invalid("mcp"));
            }
        }
        if let Some(sp) = &self.sessions {
            let plain = |g: &str| !g.split(['/', '\\']).any(|c| c == "..") && !g.contains('\0');
            let path_ok = |p: &str| {
                p.len() <= MAX_SESSIONS_PATH
                    && p.split('.').all(|k| {
                        !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    })
            };
            let glob_ok = plain(&sp.glob)
                && match (sp.glob.starts_with("{config_dir}/"), &sp.config_dir) {
                    (true, Some(dir)) => dir.starts_with("{home}/") && plain(dir),
                    (true, None) => false,
                    (false, dir) => sp.glob.starts_with("{home}/") && dir.is_none(),
                };
            // Engine 54: one JSON document per session, for a chat kind run by the built-in bridge only (no terminal, no adapter of its
            // own), its keys top-level names; it is resumed by `session/load`, so it needs no `[resume] argv`.
            let top = |k: &str| {
                !k.is_empty()
                    && k.len() <= MAX_SESSIONS_PATH
                    && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            };
            let document_ok = match sp.format.as_deref() {
                None => sp.title_at.is_empty(),
                Some(SESSIONS_DOCUMENT) => {
                    self.min_engine >= 54
                        && self.adapter.is_none()
                        && self.process.launch.is_empty()
                        && self.structured.as_ref().is_some_and(|s| s.acp.is_some())
                        && glob_ok
                        && sp.glob.ends_with(".json")
                        && sp.select.is_none()
                        && !sp.title
                        && sp.title_skip.is_empty()
                        && !sp.launch_args
                        && sp.id_after.is_none()
                        && !sp.id_filename
                        && !sp.append_system_prompt
                        && top(&sp.id)
                        && top(&sp.cwd)
                        && (sp.time.is_empty() || top(&sp.time))
                        && (sp.title_at.is_empty() || top(&sp.title_at))
                }
                Some(_) => false,
            };
            let ok = if sp.document() {
                document_ok
            } else {
                document_ok
                    && glob_ok
                    && (!sp.append_system_prompt || (self.min_engine >= 38 && sp.launch_args))
                    && (!sp.id_filename
                        || (self.min_engine >= 37
                            && sp
                                .glob
                                .strip_suffix("/*/*.jsonl")
                                .is_some_and(|root| !root.contains('*'))))
                    && sp.id_after.as_ref().is_none_or(|a| {
                        !a.is_empty() && a.len() <= MAX_SESSIONS_ID_AFTER && !a.contains('\0')
                    })
                    && path_ok(&sp.id)
                    && path_ok(&sp.cwd)
                    && (sp.time.is_empty() || path_ok(&sp.time))
                    && sp
                        .select
                        .as_ref()
                        .is_none_or(|s| path_ok(&s.path) && !s.equals.is_empty())
                    && (!sp.title || self.reply.is_some())
                    && sp.title_skip.len() <= MAX_SESSIONS_TITLE_SKIP
                    && sp.title_skip.iter().all(|t| {
                        !t.is_empty()
                            && t.len() <= MAX_SESSIONS_TITLE_SKIP_BYTES
                            && !t.contains('\0')
                    })
                    && self.resume.as_ref().is_some_and(|r| {
                        r.argv.len() > 1 && r.argv.iter().any(|a| a.contains("{session_id}"))
                    })
            };
            if !ok {
                return Err(invalid("sessions"));
            }
        }
        if let Some(sp) = &self.session {
            let args_ok = sp.id_args.is_empty()
                || (sp.id_args.iter().any(|a| a.contains("{session_id}"))
                    && sp.id_args.iter().all(|a| !a.contains('\0')));
            let file_ok = sp.file.as_ref().is_none_or(|f| {
                self.file_glob_start_ok(&f.glob)
                    && !f.glob.split(['/', '\\']).any(|c| c == "..")
                    && !f.glob.contains('\0')
                    && !f.id.is_empty()
                    && !f.cwd.is_empty()
                    && f.select.as_ref().is_none_or(|s| !s.path.is_empty())
            });
            if !args_ok || !file_ok || (!sp.id_args.is_empty() && sp.file.is_some()) {
                return Err(invalid("session"));
            }
        }
        // ADR-0117 decision 2: a hold rule needs engine 8, and never outranks a blocked rule (a permission question drawn over a viewer
        // must still read as blocked).
        let lowest_blocked = self
            .rules
            .iter()
            .filter(|r| r.state == RuleState::Blocked)
            .map(|r| r.priority)
            .min();
        for (i, r) in self.rules.iter().enumerate() {
            if r.state == RuleState::Hold
                && (self.min_engine < 8 || lowest_blocked.is_some_and(|b| r.priority >= b))
            {
                return Err(invalid(format!("rules[{i}].state")));
            }
        }
        for (name, list) in [("ready", &self.ready), ("typed", &self.typed)] {
            for (i, r) in list.iter().enumerate() {
                if r.state != RuleState::Idle {
                    return Err(invalid(format!("{name}[{i}].state")));
                }
            }
        }
        if let Some(re) = &self.input_box {
            let ok = crate::rules::compile(re).is_ok_and(|r| {
                let names: Vec<_> = r.capture_names().flatten().collect();
                let frame = [
                    "agora_frame_top",
                    "agora_frame_bottom",
                    "agora_frame_prompt",
                    "agora_frame_rows",
                ];
                let borders = frame.iter().filter(|name| names.contains(name)).count();
                let plain = names.contains(&"agora_plain");
                r.captures_len() >= 2
                    && if plain {
                        self.min_engine >= 23 && borders == 0
                    } else {
                        borders == 0 || (self.min_engine >= 23 && borders == frame.len())
                    }
            });
            if !ok {
                return Err(invalid("input_box"));
            }
        }
        if let Some(fold) = &self.paste_fold {
            // It reads the box `input_box` finds, and a placeholder that matches empty text would stand for an empty box.
            let ok = self.input_box.is_some()
                && (1..=MAX_PASTE_FOLD_OVER).contains(&fold.over)
                && crate::rules::compile(&whole(&fold.placeholder)).is_ok_and(|r| !r.is_match(""))
                && crate::rules::compile(&after_text(&fold.placeholder)).is_ok();
            if !ok {
                return Err(invalid("paste_fold"));
            }
        }
        if let Some(waits) = &self.waits {
            // Each names a `blocked` rule of `[[rules]]`, in one list only: a screen the person must answer, never an idle box.
            let blocked = |id: &String| {
                self.rules
                    .iter()
                    .any(|r| r.id == *id && r.state == RuleState::Blocked)
            };
            let ok = waits.first_run.iter().chain(&waits.update).all(blocked)
                && !waits.first_run.iter().any(|id| waits.update.contains(id))
                && waits.ready_after_ms <= MAX_READY_AFTER_MS;
            if !ok {
                return Err(invalid("waits"));
            }
        }
        if let Some(scroll) = &self.box_scroll {
            // It stands in for `input_box` on a scrolled box; its marker must read the row count and never match an empty row.
            let ok = self.input_box.is_some()
                && scroll.indent <= MAX_BOX_SCROLL_COLUMNS
                && (1..=MAX_BOX_SCROLL_COLUMNS).contains(&scroll.inset)
                && crate::rules::compile(&whole(&scroll.marker))
                    .is_ok_and(|r| !r.is_match("") && r.captures_len() >= 2);
            if !ok {
                return Err(invalid("box_scroll"));
            }
        }
        self.validate_launch()?;
        self.validate_anchors()?;
        self.validate_hooks()?;
        self.validate_status_line()?;
        for (name, list) in [
            ("rules", &self.rules),
            ("ready", &self.ready),
            ("typed", &self.typed),
        ] {
            // ADR-0117 decision 3: anchored regions in `[[rules]]` only; `[[ready]]` and `[[typed]]` gate typing and keep the
            // bottom-anchored regions.
            let anchors: &[Anchor] = if name == "rules" { &self.anchor } else { &[] };
            Self::validate_rules(name, list, anchors)?;
        }
        // G005: every regex the node compiles for this manifest, together.
        let regexes = self.anchor.len()
            + usize::from(self.input_box.is_some())
            // t-6193: the placeholder alone, and after some text.
            + 2 * usize::from(self.paste_fold.is_some())
            + usize::from(self.box_scroll.is_some())
            + [&self.rules, &self.ready, &self.typed]
                .iter()
                .flat_map(|list| list.iter())
                .map(|r| {
                    usize::from(r.regex.is_some())
                        + r.all
                            .iter()
                            .chain(&r.any)
                            .chain(&r.not)
                            .filter(|c| c.regex.is_some())
                            .count()
                })
                .sum::<usize>();
        if regexes > MAX_REGEXES {
            return Err(invalid("regexes"));
        }
        // #1150: phrases are found with runs of whitespace as one space, so a prompt holding a footer word the input box breaks in its
        // middle would read as the footer once typed. Only a regex sees the rows as they are: every `[[typed]]` rule must need one to
        // match, its own or one in `all` (one in `any` need not match, one in `not` only excludes), and not one that matches empty
        // text (`''`, `^`, `.*`, `\s*`), which every screen passes.
        for (i, r) in self.typed.iter().enumerate() {
            let needs_regex = r
                .regex
                .iter()
                .chain(r.all.iter().filter_map(|c| c.regex.as_ref()))
                .any(|re| crate::rules::compile(re).is_ok_and(|r| !r.is_match("")));
            if !needs_regex {
                return Err(invalid(format!("typed[{i}].regex")));
            }
        }
        Ok(())
    }

    fn validate_launch(&self) -> Result<(), ManifestError> {
        let options = &self.launch.option;
        if (!options.is_empty() && self.min_engine < 2) || options.len() > MAX_LAUNCH_OPTIONS {
            return Err(invalid("launch.option"));
        }
        let mut ids = HashSet::new();
        for (i, o) in options.iter().enumerate() {
            let at = |f: &str| invalid(format!("launch.option[{i}].{f}"));
            if !valid_option_id(&o.id) || !ids.insert(o.id.as_str()) {
                return Err(at("id"));
            }
            if !fluent_id(&o.label) {
                return Err(at("label"));
            }
            let args_ok = !o.args.is_empty()
                && o.args.len() <= MAX_OPTION_ARGS
                && o.args
                    .iter()
                    .all(|a| !a.trim().is_empty() && a.len() <= 256 && !a.contains('\0'));
            if !args_ok {
                return Err(at("args"));
            }
            // A flag known to make an agent act without asking must be declared as such, so a mislabelled option cannot dodge the
            // node's `skip_permissions` policy, the confirmation or the badge.
            if !o.skips_permissions && o.args.iter().any(|a| skips_permissions_flag(a)) {
                return Err(at("skips_permissions"));
            }
            // `off_args` only turn a permission-skipping option off: they need the engine, the option's own flag, and never a flag that skips.
            if !o.off_args.is_empty()
                && (self.min_engine < 45
                    || !o.skips_permissions
                    || o.off_args.len() > MAX_OPTION_ARGS
                    || o.off_args.iter().any(|a| {
                        a.trim().is_empty()
                            || a.len() > 256
                            || a.contains('\0')
                            || skips_permissions_flag(a)
                    }))
            {
                return Err(at("off_args"));
            }
        }
        // ADR-0066: settings. Same id rules as options (the two share no id: a start names both by id); `args` must use `{value}`;
        // listed values and the default are values a start could give; a setting can never add a flag that skips permissions.
        let settings = &self.launch.setting;
        if (!settings.is_empty() && self.min_engine < 3) || settings.len() > MAX_LAUNCH_SETTINGS {
            return Err(invalid("launch.setting"));
        }
        let mut setting_ids = HashSet::new();
        for (i, st) in settings.iter().enumerate() {
            let at = |f: &str| invalid(format!("launch.setting[{i}].{f}"));
            if !valid_option_id(&st.id)
                || ids.contains(st.id.as_str())
                || !setting_ids.insert(st.id.as_str())
            {
                return Err(at("id"));
            }
            if !fluent_id(&st.label) {
                return Err(at("label"));
            }
            let args_ok = !st.args.is_empty()
                && st.args.len() <= MAX_OPTION_ARGS
                && st.args.iter().any(|a| a.contains("{value}"))
                && st
                    .args
                    .iter()
                    .all(|a| !a.trim().is_empty() && a.len() <= 256 && !a.contains('\0'))
                && !st.args.iter().any(|a| skips_permissions_flag(a));
            if !args_ok {
                return Err(at("args"));
            }
            let mut seen = HashSet::new();
            if st.values.len() > MAX_SETTING_VALUES
                || !st
                    .values
                    .iter()
                    .all(|v| valid_setting_value(v) && seen.insert(v.as_str()))
            {
                return Err(at("values"));
            }
            if let Some(d) = &st.default {
                if st.args_for(d).is_none() {
                    return Err(at("default"));
                }
            }
        }
        Ok(())
    }

    /// ADR-0118 decision 8: a known format, a flag that holds `{hooks_file}` (none for a format of [`HOOK_FLAG_FORMATS`], which needs
    /// engine 19), `trust_ms` in 1000..=60000, at most [`MAX_HOOK_EVENTS`]
    /// events; event names of `A-Za-z0-9_` and a session path of `A-Za-z0-9_.` (they go into a shell command, quoted, and stay plain
    /// words on any shell), and matchers of printable characters (they go into JSON only), each at most [`MAX_HOOK_TEXT`].
    fn validate_hooks(&self) -> Result<(), ManifestError> {
        let Some(h) = &self.hooks else {
            return Ok(());
        };
        let text = |t: &str| {
            !t.is_empty()
                && t.chars().count() <= MAX_HOOK_TEXT
                && t.chars().all(|c| !c.is_control())
        };
        let word = |t: &str, extra: &[u8]| {
            !t.is_empty()
                && t.len() <= MAX_HOOK_TEXT
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || extra.contains(&b))
        };
        let at = |f: &str| invalid(format!("hooks.{f}"));
        let bash_env = self
            .status_line
            .as_ref()
            .is_some_and(|s| s.windows_bash_env.is_some());
        if h.windows_shell.as_deref().is_some_and(|s| match s {
            "powershell" => self.min_engine < 21 || !HOOK_FLAG_FORMATS.contains(&h.format.as_str()),
            "git_bash" => {
                self.min_engine < 26 || !HOOK_FORMATS.contains(&h.format.as_str()) || !bash_env
            }
            _ => true,
        }) {
            return Err(at("windows_shell"));
        }
        if h.windows_powershell_min_version.is_some()
            && (self.min_engine < 40
                || h.format != "claude_settings_json"
                || h.windows_shell.as_deref() != Some("git_bash"))
        {
            return Err(at("windows_powershell_min_version"));
        }
        if h.windows_direct.as_ref().is_some_and(|d| {
            self.min_engine < 57
                || h.format != "claude_settings_json"
                || h.windows_shell.as_deref() != Some("git_bash")
                || !text(&d.product)
        }) {
            return Err(at("windows_direct"));
        }
        if HOOK_FLAG_FORMATS.contains(&h.format.as_str()) {
            if self.min_engine < 19 {
                return Err(at("min_engine"));
            }
            if !h.flag.is_empty() {
                return Err(at("flag"));
            }
        } else if !HOOK_FORMATS.contains(&h.format.as_str()) {
            return Err(at("format"));
        } else if !h.flag.iter().any(|a| a.contains("{hooks_file}"))
            || h.flag.iter().any(|a| a.contains('\0'))
        {
            return Err(at("flag"));
        }
        if h.session.as_deref().is_some_and(|s| !word(s, b".")) {
            return Err(at("session"));
        }
        if !(1000..=60_000).contains(&h.trust_ms) {
            return Err(at("trust_ms"));
        }
        // ADR-0161 Amendment B: engine 55; a name and the events around a call go together, and an id needs the name.
        for (path, field) in [(&h.tool, "tool"), (&h.call, "call")] {
            if path
                .as_deref()
                .is_some_and(|p| self.min_engine < 55 || !word(p, b".") || h.tool.is_none())
            {
                return Err(at(field));
            }
        }
        for (i, e) in h.event.iter().enumerate() {
            if h.event.iter().any(|o| o.name == e.name && o.call != e.call)
                || (e.call.is_some() && (h.tool.is_none() || e.state != HookState::Working))
            {
                return Err(at(&format!("event[{i}].call")));
            }
        }
        let has = |part| h.event.iter().any(|e| e.call == Some(part));
        if h.tool.is_some() && !(has(HookCall::Start) && has(HookCall::End)) {
            return Err(at("tool"));
        }
        if h.ended_tools.as_ref().is_some_and(|names| {
            h.tool.is_none()
                || names.is_empty()
                || names.len() > MAX_ENDED_TOOLS
                || names.iter().any(|n| !text(n) || n.len() > 64)
        }) {
            return Err(at("ended_tools"));
        }
        if h.event.len() > MAX_HOOK_EVENTS {
            return Err(at("event"));
        }
        for (i, e) in h.event.iter().enumerate() {
            if !word(&e.name, b"") || e.matcher.as_deref().is_some_and(|m| !text(m)) {
                return Err(at(&format!("event[{i}]")));
            }
            // ADR-0175 decision 1: engine 33; every entry of one event name says the same (the node maps the name), and one name at
            // most ends a turn.
            if e.mail.is_some()
                && (self.min_engine < 33
                    || h.event.iter().any(|o| o.name == e.name && o.mail != e.mail)
                    || (e.mail == Some(HookMail::Stop)
                        && h.event
                            .iter()
                            .any(|o| o.name != e.name && o.mail == Some(HookMail::Stop))))
            {
                return Err(at(&format!("event[{i}].mail")));
            }
        }
        if !h.settings.is_empty()
            && (self.min_engine < 32
                || h.format != "claude_settings_json"
                || h.settings.len() > MAX_HOOK_SETTINGS
                || h.settings
                    .keys()
                    .any(|k| !word(k, b"") || k.contains('_') || k == "hooks" || k == "statusLine"))
        {
            return Err(at("settings"));
        }
        // t-6331: engine 34, both or neither, the format its route is written for, and an event that ends a turn.
        if h.stand.is_some() || h.stand_max_s.is_some() {
            let format = match h.stand {
                Some(HookStand::AsyncRewake) => "claude_settings_json",
                Some(HookStand::BlockingStop) => "codex_config_flags",
                None => "",
            };
            if self.min_engine < 34
                || h.format != format
                || !h
                    .stand_max_s
                    .is_some_and(|s| (MIN_STAND_S..=MAX_STAND_S).contains(&s))
                || !h.event.iter().any(|e| e.mail == Some(HookMail::Stop))
            {
                return Err(at("stand"));
            }
        }
        // ADR-0200 layer 1 (t-12291): engine 49 and the one format whose hook can wait for an answer (Codex shows no dialog while its
        // hook waits: Amendment A, item 2); every entry of one event name says the same; at most one `permission` event, with no
        // matcher (the tool's every permission prompt), and `ask_max_s` exactly when there is one.
        let mut permissions = 0;
        for (i, e) in h.event.iter().enumerate() {
            let Some(ask) = e.ask else {
                continue;
            };
            if self.min_engine < 49
                || h.format != "claude_settings_json"
                || h.event.iter().any(|o| o.name == e.name && o.ask != e.ask)
                || (ask == HookAsk::Permission && e.matcher.is_some())
            {
                return Err(at(&format!("event[{i}].ask")));
            }
            if ask == HookAsk::Permission {
                permissions += 1;
                if permissions > 1 {
                    return Err(at(&format!("event[{i}].ask")));
                }
            }
        }
        let in_range = h
            .ask_max_s
            .is_some_and(|s| (MIN_ASK_S..=MAX_ASK_S).contains(&s));
        if (permissions == 1 && !in_range) || (permissions == 0 && h.ask_max_s.is_some()) {
            return Err(at("ask_max_s"));
        }
        Ok(())
    }

    /// ADR-0091 step 4: engine 10, a known format, a flag that holds `{settings_file}` (the same as `[hooks] flag` when both are there),
    /// 1 to [`MAX_STATUS_WINDOWS`] windows whose paths are dotted words of `A-Za-z0-9_` (they go into a shell command, quoted, and stay
    /// plain words on any shell) and whose length is 1 to [`MAX_STATUS_MINUTES`] minutes; the settings place, when given, as an
    /// environment variable name of `A-Z0-9_`, a folder `~/...` or absolute, and a file name, none climbing out with `..`.
    fn validate_status_line(&self) -> Result<(), ManifestError> {
        let Some(s) = &self.status_line else {
            return Ok(());
        };
        let at = |f: &str| invalid(format!("status_line.{f}"));
        if s.windows_bash_env
            .as_deref()
            .is_some_and(|name| self.min_engine < 18 || !credential_name_ok(name))
        {
            return Err(at("windows_bash_env"));
        }
        if self.min_engine < 10 {
            return Err(at("min_engine"));
        }
        if !HOOK_FORMATS.contains(&s.format.as_str()) {
            return Err(at("format"));
        }
        if !s.flag.iter().any(|a| a.contains("{settings_file}"))
            || s.flag.iter().any(|a| a.contains('\0'))
        {
            return Err(at("flag"));
        }
        if let Some(h) = &self.hooks {
            let as_hooks: Vec<String> = s
                .flag
                .iter()
                .map(|a| a.replace("{settings_file}", "{hooks_file}"))
                .collect();
            if h.format != s.format || h.flag != as_hooks {
                return Err(at("flag"));
            }
        }
        let path_ok = |p: &str| {
            !p.is_empty()
                && p.len() <= MAX_STATUS_PATH
                && p.split('.').all(|k| {
                    !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })
        };
        if s.window.is_empty()
            || s.window.len() > MAX_STATUS_WINDOWS
            || !s.window.iter().all(|w| {
                path_ok(&w.percent)
                    && path_ok(&w.resets)
                    && (1..=MAX_STATUS_MINUTES).contains(&w.minutes)
            })
        {
            return Err(at("window"));
        }
        let env_ok = |e: &str| {
            !e.is_empty()
                && e.len() <= 64
                && e.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        };
        let no_climb = |p: &str| {
            !p.contains('\0') && !p.split(['/', '\\']).any(|c| c == "..") && p.len() <= 256
        };
        let dir_ok =
            |d: &str| (d.starts_with("~/") || std::path::Path::new(d).is_absolute()) && no_climb(d);
        let file_ok = |f: &str| {
            !f.is_empty()
                && f != "."
                && f != ".."
                && f.len() <= 64
                && f.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        let place = (&s.config_dir_env, &s.config_dir, &s.user_settings);
        let place_ok = match place {
            (None, None, None) => true,
            (env, dir, Some(file)) => {
                (env.is_some() || dir.is_some())
                    && env.as_deref().is_none_or(env_ok)
                    && dir.as_deref().is_none_or(dir_ok)
                    && file_ok(file)
            }
            _ => false,
        };
        if !place_ok {
            return Err(at("user_settings"));
        }
        Ok(())
    }

    /// ADR-0117 decision 3: at most [`MAX_ANCHORS`], each id unique and of `a-z0-9_`, its regex valid, `search` in 1..=200, and engine 9.
    fn validate_anchors(&self) -> Result<(), ManifestError> {
        if self.anchor.is_empty() {
            return Ok(());
        }
        if self.min_engine < 9 || self.anchor.len() > MAX_ANCHORS {
            return Err(invalid("anchor"));
        }
        let mut ids = HashSet::new();
        for (i, a) in self.anchor.iter().enumerate() {
            let at = |f: &str| invalid(format!("anchor[{i}].{f}"));
            let id_ok = !a.id.is_empty()
                && a.id.len() <= MAX_ANCHOR_ID
                && a.id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            if !id_ok || !ids.insert(a.id.as_str()) {
                return Err(at("id"));
            }
            crate::rules::compile(&a.regex).map_err(|_| at("regex"))?;
            if !(1..=200).contains(&a.search) {
                return Err(at("search"));
            }
        }
        Ok(())
    }

    fn validate_rules(name: &str, rules: &[Rule], anchors: &[Anchor]) -> Result<(), ManifestError> {
        if rules.len() > MAX_RULES {
            return Err(invalid(name.to_string()));
        }
        let mut ids = HashSet::new();
        for (i, r) in rules.iter().enumerate() {
            let at = |f: &str| invalid(format!("{name}[{i}].{f}"));
            if r.id.is_empty() || !ids.insert(r.id.as_str()) {
                return Err(at("id"));
            }
            if r.all.len() + r.any.len() + r.not.len() > MAX_CONDITIONS {
                return Err(at("conditions"));
            }
            crate::rules::Region::parse(&r.region, anchors).ok_or_else(|| at("region"))?;
            let own = r.contains.is_some() || r.regex.is_some();
            if r.contains.is_some() && r.regex.is_some() {
                // Exactly one of `contains`/`regex`, like every condition in `all`/`any`/`not`: the
                // detector would silently drop a rule that names both.
                return Err(at("conditions"));
            }
            if !own && r.all.is_empty() && r.any.is_empty() {
                // A rule with only `not` would match every screen without that text: too easy to get wrong.
                return Err(at("conditions"));
            }
            for (name, c) in r.contains.iter().map(|c| ("contains", c)) {
                if c.is_empty() {
                    return Err(at(name));
                }
            }
            if let Some(re) = &r.regex {
                crate::rules::compile(re).map_err(|_| at("regex"))?;
            }
            for (group, list) in [("all", &r.all), ("any", &r.any), ("not", &r.not)] {
                for (j, c) in list.iter().enumerate() {
                    let ok = match (&c.contains, &c.regex) {
                        (Some(s), None) => !s.is_empty(),
                        (None, Some(re)) => crate::rules::compile(re).is_ok(),
                        _ => false, // exactly one of contains/regex
                    };
                    if !ok {
                        return Err(at(&format!("{group}[{j}]")));
                    }
                }
            }
        }
        Ok(())
    }
}

/// An `install_dirs` entry: `~/` then one or more plain components (letters, digits, `.`, `_`, `-`), no `.` or `..` component, at
/// most [`MAX_INSTALL_DIR_BYTES`]; so it names a folder inside the user's home and nothing else. Not one of [`NOT_INSTALL_DIRS`], a
/// folder in one, or a folder that holds one.
fn install_dir_ok(d: &str) -> bool {
    let Some(rest) = d.strip_prefix("~/") else {
        return false;
    };
    // agora-86's review of #1262: a program found by its full path opens its whole folder to a confined agent for reading, so a
    // folder of secrets, or one that holds one, is never an install folder (the node's `SECRET_HOME_FOLDERS`, and its own `~/.agora`).
    let secret = NOT_INSTALL_DIRS.iter().any(|f| {
        rest == *f
            || rest.strip_prefix(f).is_some_and(|r| r.starts_with('/'))
            || f.strip_prefix(rest).is_some_and(|r| r.starts_with('/'))
    });
    d.len() <= MAX_INSTALL_DIR_BYTES
        && !secret
        && !rest.is_empty()
        && rest.split('/').all(|c| {
            !c.is_empty()
                && c != "."
                && c != ".."
                && c.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod launch_tests {
    use super::*;

    fn with(launch: &str) -> String {
        format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"k\"]\n{launch}")
    }

    const SKIP: &str = "[[launch.option]]\nid = \"skip-permissions\"\nlabel = \"option-skip-permissions\"\nargs = [\"--yes\"]\nskips_permissions = true\n";

    #[test]
    fn only_engine_48_and_later_accept_a_scope_choice() {
        let at = |engine, value: &str| {
            Manifest::parse(
                &with(value).replace("min_engine = 2", &format!("min_engine = {engine}")),
            )
        };
        assert_eq!(at(1, "").unwrap().process.end_own_scope, None);
        for value in [true, false] {
            let field = format!("end_own_scope = {value}");
            assert!(at(47, &field).is_err());
            assert_eq!(at(48, &field).unwrap().process.end_own_scope, Some(value));
        }
        assert!(at(48, "end_own_scope = 0").is_err());
    }

    fn plain(tail: &str) -> String {
        format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n{tail}")
    }

    /// ADR-0199: `[paste] names `path`, `acp` or `none`, and a prefix (for `path` only, at most 8 of `[A-Za-z0-9@#/._-]`), from engine 47.
    #[test]
    fn paste_says_how_a_kind_takes_an_image() {
        let at = |engine: u32, paste: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n{paste}"
            ))
        };
        let m = at(47, "[paste]\nimage = \"path\"\nimage_prefix = \"@\"\n").unwrap();
        assert_eq!(
            m.paste,
            Some(PasteSpec {
                image: "path".into(),
                image_prefix: "@".into()
            })
        );
        assert!(at(47, "[paste]\nimage = \"acp\"\n").is_ok());
        assert!(at(47, "[paste]\nimage = \"none\"\n").is_ok());
        assert_eq!(at(47, "").unwrap().paste, None);
        for bad in [
            "[paste]\nimage = \"clipboard\"\n",
            "[paste]\nimage = \"\"\n",
            "[paste]\nimage = \"path\"\nimage_prefix = \"a b\"\n",
            "[paste]\nimage = \"path\"\nimage_prefix = \"123456789\"\n",
            "[paste]\nimage = \"path\"\nimage_prefix = \"\\u001b[\"\n",
            "[paste]\nimage = \"path\"\nimage_prefix = \";reboot;\"\n",
            "[paste]\nimage = \"path\"\nimage_prefix = \"`x`\"\n",
            "[paste]\nimage = \"path\"\nimage_prefix = \"$HOME\"\n",
            "[paste]\nimage = \"path\"\nimage_prefix = \"a|b\"\n",
            "[paste]\nimage = \"acp\"\nimage_prefix = \"@\"\n",
            "[paste]\nimage = \"path\"\nkey = \"alt+v\"\n",
        ] {
            assert!(at(47, bad).is_err(), "{bad}");
        }
        // An engine before 47 cannot name it.
        assert!(at(46, "[paste]\nimage = \"path\"\n").is_err());
    }

    /// #1262: `install_dirs` names folders inside the user's home only (`~/` and plain components, at most four), needs engine 13,
    /// and maps under the home given.
    #[test]
    fn install_dirs_stay_inside_the_home() {
        let at = |engine: u32, dirs: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\ninstall_dirs = {dirs}\n[process]\nlaunch = [\"k\"]\n"
            ))
        };
        let m = at(13, r#"["~/.wrongstack/bin", "~/tools/k-1.0/bin"]"#).unwrap();
        // Only whole names count: `~/.sshx` and `~/.config/ghq` are not secret folders.
        assert!(at(13, r#"["~/.sshx/bin", "~/.config/ghq/bin"]"#).is_ok());
        let home = std::path::Path::new("/home/u");
        assert_eq!(
            m.install_dirs_in(home),
            [home.join(".wrongstack/bin"), home.join("tools/k-1.0/bin")]
        );
        assert!(at(13, "[]").unwrap().install_dirs_in(home).is_empty());
        for bad in [
            r#"["/usr/local/bin"]"#,
            r#"["~"]"#,
            r#"["~/"]"#,
            r#"["~/../etc"]"#,
            r#"["~/a/../../b"]"#,
            r#"["~/./a"]"#,
            r#"["~/a//b"]"#,
            r#"["~/a b"]"#,
            r#"["~/a\\b"]"#,
            r#"["$HOME/bin"]"#,
            r#"["~/a", "~/b", "~/c", "~/d", "~/e"]"#,
            // A folder of secrets, a folder in one, one that holds one, and the node's own.
            r#"["~/.ssh"]"#,
            r#"["~/.gnupg/bin"]"#,
            r#"["~/.config"]"#,
            r#"["~/.config/gh/bin"]"#,
            r#"["~/.agora/bin"]"#,
        ] {
            assert!(at(13, bad).is_err(), "{bad}");
        }
        let long = format!(r#"["~/{}"]"#, "a".repeat(MAX_INSTALL_DIR_BYTES));
        assert!(at(13, &long).is_err());
        // An engine before 13 cannot name them.
        assert!(at(12, r#"["~/.wrongstack/bin"]"#).is_err());
    }

    /// ADR-0168: `[transcript]` needs a format this engine reads and the engine that first read it (27, Codex's 28, WrongStack's
    /// 29), and the
    /// `[usage.file]` and `[reply]` it reads by.
    #[test]
    fn a_transcript_section_names_a_known_format_and_needs_the_file_and_the_person() {
        let usage = "[usage]\nsource = \"file\"\n[usage.file]\nglob = \"{home}/.t/*.jsonl\"\ncwd = \"cwd\"\nmodel = \"m\"\ninput = \"i\"\noutput = \"o\"\nmode = \"delta\"\n";
        let reply = "[reply]\nselect = { path = \"type\", equals = \"message\" }\nrole = \"role\"\nperson = \"user\"\nagent = \"assistant\"\nparts = \"content\"\n";
        let transcript = "[transcript]\nformat = \"claude-code.jsonl.v1\"\n";
        let at = |engine: u32, body: &str| {
            Manifest::parse(&format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n{body}"))
        };
        let m = at(27, &format!("{usage}{reply}{transcript}")).unwrap();
        assert_eq!(m.transcript.unwrap().format, "claude-code.jsonl.v1");
        assert!(at(27, &format!("{usage}{reply}"))
            .unwrap()
            .transcript
            .is_none());
        assert!(
            at(26, &format!("{usage}{reply}{transcript}")).is_err(),
            "engine 27"
        );
        assert!(
            at(27, &format!("{reply}{transcript}")).is_err(),
            "no usage file"
        );
        assert!(
            at(27, &format!("{usage}{transcript}")).is_err(),
            "no person's turns"
        );
        let codex = "[transcript]\nformat = \"codex.rollout.v1\"\n";
        assert_eq!(
            at(28, &format!("{usage}{reply}{codex}"))
                .unwrap()
                .transcript
                .unwrap()
                .format,
            "codex.rollout.v1"
        );
        assert!(
            at(27, &format!("{usage}{reply}{codex}")).is_err(),
            "Codex's format needs engine 28"
        );
        let wrongstack = "[transcript]\nformat = \"wrongstack.jsonl.v1\"\n";
        assert!(at(29, &format!("{usage}{reply}{wrongstack}")).is_ok());
        assert!(
            at(28, &format!("{usage}{reply}{wrongstack}")).is_err(),
            "WrongStack's format needs engine 29"
        );
        for bad in [
            "wrongstack.jsonl.v2",
            "opencode.v1",
            "claude-code.jsonl.v2",
            "",
            "CLAUDE-CODE.JSONL.V1",
        ] {
            let section = format!("[transcript]\nformat = \"{bad}\"\n");
            assert!(
                at(29, &format!("{usage}{reply}{section}")).is_err(),
                "{bad}"
            );
        }
        assert!(
            at(27, &format!("{usage}{reply}{transcript}path = \"x\"\n")).is_err(),
            "an unknown key"
        );
        assert!(
            at(27, &format!("{usage}{reply}[transcript]\n")).is_err(),
            "no format"
        );
    }

    /// ADR-0150: `[reply]` needs engine 14 and a `[usage.file]` (it reads that file), names every path, and tells the person from the
    /// agent.
    #[test]
    fn a_reply_section_is_bounded_and_needs_a_usage_file() {
        let usage = "[usage]\nsource = \"file\"\n[usage.file]\nglob = \"{home}/.t/*.jsonl\"\ncwd = \"cwd\"\nmodel = \"m\"\ninput = \"i\"\noutput = \"o\"\nmode = \"delta\"\n";
        let reply = "[reply]\nselect = { path = \"type\", equals = \"message\" }\nrole = \"role\"\nperson = \"user\"\nagent = \"assistant\"\nparts = \"content\"\n";
        let at = |engine: u32, body: &str| {
            Manifest::parse(&format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n{body}"))
        };
        let m = at(14, &format!("{usage}{reply}")).unwrap();
        let r = m.reply.unwrap();
        assert_eq!(
            (r.text_type.as_str(), r.text.as_str(), r.time.as_str()),
            ("text", "text", "")
        );
        assert_eq!(r.person_text_type, None);
        let distinct = format!("{usage}{reply}person_text_type = \"input_text\"\n");
        assert!(
            at(14, &distinct).is_err(),
            "distinct part types need engine 15"
        );
        assert_eq!(
            at(15, &distinct)
                .unwrap()
                .reply
                .unwrap()
                .person_text_type
                .as_deref(),
            Some("input_text")
        );
        for invalid in [String::new(), "x".repeat(MAX_REPLY_FIELD + 1)] {
            assert!(at(
                15,
                &format!("{usage}{reply}person_text_type = \"{invalid}\"\n")
            )
            .is_err());
        }
        // Engine 16: the tool's own notices in the person's role, told apart by an origin and by flags.
        assert_eq!(
            (r.person_origin.clone(), r.person_skip_flags.len()),
            (None, 0)
        );
        let origin = "person_origin = { path = \"origin.kind\", equals = \"human\" }\n";
        let flags = "person_skip_flags = [\"isMeta\", \"isCompactSummary\"]\n";
        for extra in [origin, flags] {
            assert!(
                at(15, &format!("{usage}{reply}{extra}")).is_err(),
                "needs engine 16"
            );
        }
        let told = at(16, &format!("{usage}{reply}{origin}{flags}"))
            .unwrap()
            .reply
            .unwrap();
        assert_eq!(
            (
                told.person_origin.map(|o| (o.path, o.equals)),
                told.person_skip_flags
            ),
            (
                Some(("origin.kind".to_string(), "human".to_string())),
                vec!["isMeta".to_string(), "isCompactSummary".to_string()]
            )
        );
        let long = "x".repeat(MAX_REPLY_FIELD + 1);
        for bad in [
            "person_origin = { path = \"\", equals = \"human\" }\n".to_string(),
            format!("person_origin = {{ path = \"origin.kind\", equals = \"{long}\" }}\n"),
            "person_skip_flags = [\"\"]\n".to_string(),
            format!("person_skip_flags = [\"{long}\"]\n"),
            "person_skip_flags = [\"a\", \"b\", \"c\", \"d\", \"e\"]\n".to_string(),
        ] {
            assert!(at(16, &format!("{usage}{reply}{bad}")).is_err(), "{bad}");
        }
        // Engine 30: a message holding tool output is not the person's.
        assert_eq!(told.person_result_type, None);
        let results = "person_result_type = \"tool_result\"\n";
        assert!(
            at(29, &format!("{usage}{reply}{results}")).is_err(),
            "needs engine 30"
        );
        assert_eq!(
            at(30, &format!("{usage}{reply}{results}"))
                .unwrap()
                .reply
                .unwrap()
                .person_result_type
                .as_deref(),
            Some("tool_result")
        );
        for invalid in [String::new(), long.clone()] {
            assert!(at(
                30,
                &format!("{usage}{reply}person_result_type = \"{invalid}\"\n")
            )
            .is_err());
        }
        assert!(at(13, &format!("{usage}{reply}")).is_err(), "engine 14");
        assert!(at(14, reply).is_err(), "no usage file to read");
        assert!(
            at(
                14,
                &format!(
                    "{usage}{}",
                    reply.replace("agent = \"assistant\"", "agent = \"user\"")
                )
            )
            .is_err(),
            "person is agent"
        );
        assert!(
            at(
                14,
                &format!(
                    "{usage}{}",
                    reply.replace("parts = \"content\"", "parts = \"\"")
                )
            )
            .is_err(),
            "an empty path"
        );
        assert!(
            at(14, &format!("{usage}{reply}extra = 1\n")).is_err(),
            "an unknown key"
        );
    }

    /// ADR-0117 decision 1: `[detection]` gives the timing gate, within its bounds; absent, there is none.
    #[test]
    fn detection_timings_are_bounded() {
        assert!(Manifest::parse(&with("")).unwrap().detection.is_none());
        let m = Manifest::parse(&with(
            "[detection]\nidle_confirm_ms = 300\nblocked_hold_ms = 800\n",
        ))
        .unwrap();
        let t = m.detection.unwrap().timing();
        assert_eq!(
            (t.idle_confirm.as_millis(), t.blocked_hold.as_millis()),
            (300, 800)
        );
        for bad in [
            "idle_confirm_ms = 2001",
            "blocked_hold_ms = 5001",
            "blocked_hold_ms = 800",
            "idle_confirm_ms = -1",
            "other = 1",
        ] {
            assert!(
                Manifest::parse(&with(&format!("[detection]\n{bad}\n"))).is_err(),
                "{bad}"
            );
        }
    }

    /// ADR-0122 step 5: `[skills]` says how a kind loads a folder of shared skills; its flag must name the folder, and a layout this
    /// engine does not know refuses the manifest. A manifest without it gives no skill.
    #[test]
    fn skills_name_their_folder_in_a_known_layout() {
        assert!(Manifest::parse(&with("")).unwrap().skills.is_none());
        let m = Manifest::parse(&with(
            "[skills]\nlayout = \"claude_plugin\"\nflag = [\"--plugin-dir\", \"{skills_dir}\"]\n",
        ))
        .unwrap();
        let sk = m.skills.unwrap();
        assert_eq!(sk.layout, SkillsLayout::ClaudePlugin);
        assert_eq!(
            crate::inject::skills_args(&sk, std::path::Path::new("/d/s")).unwrap(),
            ["--plugin-dir", "/d/s"]
        );
        for bad in [
            "[skills]\nlayout = \"claude_plugin\"\nflag = [\"--plugin-dir\"]\n",
            "[skills]\nlayout = \"zip\"\nflag = [\"{skills_dir}\"]\n",
            "[skills]\nlayout = \"claude_plugin\"\nflag = [\"{skills_dir}\"]\nextra = 1\n",
        ] {
            assert!(Manifest::parse(&with(bad)).is_err(), "{bad}");
        }
    }

    /// ADR-0122 Amendment B: Codex's plugin cache layout names its plugin (`{plugin_id}`), never a folder, needs engine 20, and its
    /// flag keeps the braces of an inline TOML table; only the node's own plugin id is put in it.
    #[test]
    fn the_codex_plugin_cache_layout_names_its_plugin_from_engine_20() {
        let at = |engine: u32, tail: &str| {
            Manifest::parse(
                &with(tail).replace("min_engine = 2\n", &format!("min_engine = {engine}\n")),
            )
        };
        let codex = "[skills]\nlayout = \"codex_plugin_cache\"\nflag = [\"-c\", \"plugins={\\\"{plugin_id}\\\"={enabled=true}}\"]\n";
        let sk = at(20, codex).unwrap().skills.unwrap();
        assert_eq!(sk.layout, SkillsLayout::CodexPluginCache);
        assert_eq!(
            crate::inject::plugin_args(&sk, "shared-with-agents-agent-1@agora-shared").unwrap(),
            [
                "-c",
                "plugins={\"shared-with-agents-agent-1@agora-shared\"={enabled=true}}"
            ]
        );
        for id in [
            "",
            "no-marketplace",
            "a@b@c",
            "x\"=1}@y",
            "A@b",
            "a b@c",
            "@agora-shared",
            "x@",
        ] {
            assert!(crate::inject::plugin_args(&sk, id).is_err(), "{id}");
        }
        assert!(
            at(19, codex).is_err(),
            "engine 19 does not know the layout's rules"
        );
        assert!(
            at(20, &codex.replace("{plugin_id}", "{skills_dir}")).is_err(),
            "it names no folder"
        );
        assert!(
            at(20, &codex.replace("codex_plugin_cache", "claude_plugin")).is_err(),
            "another layout names its folder"
        );
        assert!(
            at(20, &codex.replace("]\n", ", \"{skills_dir}\"]\n")).is_err(),
            "nor a folder beside its plugin"
        );
        let claude =
            "[skills]\nlayout = \"claude_plugin\"\nflag = [\"--plugin-dir\", \"{skills_dir}\"]\n";
        assert!(at(20, claude).is_ok());
        assert!(
            at(20, &claude.replace("]\n", ", \"{plugin_id}\"]\n")).is_err(),
            "a folder layout names no plugin"
        );
    }

    /// ADR-0213: a rule names exactly one tool, from engine 56, for a kind whose settings file the node writes.
    #[test]
    fn unasked_rule_names_one_tool_from_engine_56() {
        let at = |engine: u32, rule: &str, format: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n\
                 [mcp]\nmethod = \"cli_flag\"\nflag = [\"--m\"]\nunasked_rule = \"{rule}\"\n\
                 [hooks]\nformat = \"{format}\"\nsession = \"session_id\"\n{}\
                 [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n",
                if format == "claude_settings_json" {
                    "flag = [\"--settings\", \"{hooks_file}\"]\n"
                } else {
                    ""
                }
            ))
        };
        let claude = "claude_settings_json";
        let rule = "mcp__agora-mesh__{tool}";
        assert_eq!(
            at(56, rule, claude)
                .unwrap()
                .mcp
                .unwrap()
                .unasked_rule
                .as_deref(),
            Some(rule)
        );
        assert!(at(55, rule, claude).is_err());
        assert!(at(56, rule, "codex_config_flags").is_err());
        for bad in [
            "mcp__agora-mesh",
            "{tool}",
            "mcp__agora-mesh__*{tool}",
            "Bash({tool})",
            "a{tool}{tool}",
            "mcp__other__{tool}",
            "mcp__agora-mesh__{tool}__x",
            "mcp__agora-mesh-other__{tool}",
            "mcp__other_agora-mesh__{tool}",
            "",
        ] {
            assert!(at(56, bad, claude).is_err(), "{bad}");
        }
    }

    /// ADR-0122 Amendment C: `shared_in_config` needs engine 22 and a JSON file named by `{config_file}` in a `cli_flag`, and no other
    /// way of giving shared servers beside it.
    #[test]
    fn shared_in_config_needs_one_json_file_named_by_its_flag_from_engine_22() {
        let at = |engine: u32, tail: &str| {
            Manifest::parse(
                &with(tail).replace("min_engine = 2\n", &format!("min_engine = {engine}\n")),
            )
        };
        let one = "[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{config_file}\"]\nshared_in_config = true\n";
        assert!(at(22, one).unwrap().mcp.unwrap().shared_in_config);
        assert!(
            !at(22, &one.replace("shared_in_config = true\n", ""))
                .unwrap()
                .mcp
                .unwrap()
                .shared_in_config
        );
        assert!(at(22, &one.replace("true", "false")).is_ok());
        for (bad, why) in [
            (at(21, one), "below engine 22"),
            (
                at(22, &one.replace("cli_flag", "config_file")),
                "another method",
            ),
            (at(22, &one.replace("format = \"json\"\n", "")), "no format"),
            (
                at(22, &one.replace("path = \".agora-mcp.json\"\n", "")),
                "no file",
            ),
            (
                at(22, &one.replace("\"{config_file}\"", "\"/x.json\"")),
                "a flag that does not name the file",
            ),
            (
                at(
                    22,
                    &format!("{one}shared_flag = [\"--mcp-config\", \"{{shared_config_file}}\"]\n"),
                ),
                "with shared_flag",
            ),
            (
                at(
                    22,
                    &format!("{one}server_flag = [\"-c\", \"{{server_name}}\"]\n"),
                ),
                "with server_flag",
            ),
            (
                at(
                    22,
                    &format!("{one}server_url_flag = [\"-c\", \"{{server_name}}\"]\n"),
                ),
                "with server_url_flag",
            ),
        ] {
            assert!(bad.is_err(), "{why}");
        }
    }

    /// M8.4: a kind started through an adapter takes its skills through a variable from the closed list, with that variable's layout,
    /// and only from engine 17; a terminal kind keeps the flag. A variable the manifest also sets itself (its adapter's or ACP
    /// command's environment, a secret it reads, its account folder's variable) is refused: the node's value must be the only one.
    #[test]
    fn an_adapter_kind_takes_skills_through_a_listed_variable() {
        let acp = |engine: u32, tail: &str| {
            format!(
                "kind = \"oc\"\ndisplay_name = \"OC\"\nversion = \"1\"\nmin_engine = {engine}\n\
                 [structured]\nacp = {{ argv = [\"opencode\", \"acp\"] }}\n{tail}"
            )
        };
        let route = "[skills]\nlayout = \"skills_folder\"\nenv = \"OPENCODE_CONFIG_DIR\"\n";
        let sk = Manifest::parse(&acp(17, route)).unwrap().skills.unwrap();
        assert_eq!(sk.layout, SkillsLayout::SkillsFolder);
        assert_eq!(
            crate::inject::skills_env(&sk, std::path::Path::new("/d/skills/agent-1")),
            Some((
                "OPENCODE_CONFIG_DIR".to_string(),
                "/d/skills/agent-1".to_string()
            ))
        );
        // Controls for the refusals below: the same sections naming other variables.
        for ok in [
            acp(17, route).replace(
                "argv = [\"opencode\", \"acp\"] }",
                "argv = [\"opencode\", \"acp\"], env = { OTHER = \"/x\" } }",
            ),
            acp(
                17,
                &format!("{route}[accounts]\ncredential_env = [\"OPENAI_API_KEY\"]\n"),
            ),
            acp(
                17,
                &format!("{route}[accounts]\nconfig_dir_env = \"OPENCODE_HOME\"\n"),
            ),
        ] {
            assert!(Manifest::parse(&ok).is_ok(), "{ok}");
        }
        // Every variable on the list is free of what the node passes or sets for an adapter, and each such source would be refused.
        let m = Manifest::parse(&acp(17, route)).unwrap();
        for e in SKILLS_ENV {
            assert!(!m.skills_env_taken(e.var), "{}", e.var);
        }
        for taken in [
            "PATH",
            "home",
            "XDG_CONFIG_HOME",
            "LC_ALL",
            "TMPDIR",
            "TEMP",
            "tmp",
            "GIT_CONFIG_GLOBAL",
            "AGORA_HOME",
        ] {
            assert!(m.skills_env_taken(taken), "{taken}");
        }
        // t-4539: WrongStack's variable names the `skills/` folder below the node's folder (WrongStack 1.8.3 reads
        // `<value>/<name>/SKILL.md`; the folder above lists none), and only from engine 24, which knows it.
        let ws = "[skills]\nlayout = \"skills_folder\"\nenv = \"WRONGSTACK_SKILLS_DIRS\"\n";
        let sk = Manifest::parse(&acp(24, ws)).unwrap().skills.unwrap();
        // The folder is joined the platform's way (`\` on Windows), as the agent reads it there.
        let dir = std::path::Path::new("/d/skills/agent-1");
        assert_eq!(
            crate::inject::skills_env(&sk, dir),
            Some((
                "WRONGSTACK_SKILLS_DIRS".to_string(),
                dir.join("skills").display().to_string()
            ))
        );
        assert!(Manifest::parse(&acp(23, ws)).is_err());
        // An `[adapter]` kind takes the same route.
        let adapter = route.replace("[skills]", "[adapter]\ncommand = [\"x\"]\n[skills]");
        assert!(
            Manifest::parse(&plain(&adapter).replace("min_engine = 1", "min_engine = 17")).is_ok()
        );
        for bad in [
            // Before engine 17.
            acp(16, route),
            // A variable off the list, or with another layout.
            acp(17, &route.replace("OPENCODE_CONFIG_DIR", "XDG_CONFIG_HOME")),
            acp(17, &route.replace("skills_folder", "claude_plugin")),
            // Both routes, or the flag on an adapter kind.
            acp(17, &format!("{route}flag = [\"--skills\", \"{{skills_dir}}\"]\n")),
            acp(17, "[skills]\nlayout = \"claude_plugin\"\nflag = [\"--plugin-dir\", \"{skills_dir}\"]\n"),
            // The manifest sets the variable itself.
            acp(17, route).replace("argv = [\"opencode\", \"acp\"] }", "argv = [\"opencode\", \"acp\"], env = { OPENCODE_CONFIG_DIR = \"/x\" } }"),
            acp(17, &format!("{route}[accounts]\ncredential_env = [\"OPENCODE_CONFIG_DIR\"]\n")),
            acp(17, &format!("{route}[accounts]\nconfig_dir_env = \"OPENCODE_CONFIG_DIR\"\n")),
        ] {
            assert!(Manifest::parse(&bad).is_err(), "{bad}");
        }
        // A terminal kind: the variable, or the new layout before engine 17, is refused.
        assert!(
            Manifest::parse(&with(route).replace("min_engine = 2", "min_engine = 17")).is_err()
        );
        assert!(Manifest::parse(&with(
            "[skills]\nlayout = \"skills_folder\"\nflag = [\"--skills\", \"{skills_dir}\"]\n"
        ))
        .is_err());
    }

    /// A manifest for a newer engine is refused as too new before its fields are read, even when it uses a value this engine cannot
    /// read (here a layout no engine knows).
    #[test]
    fn a_newer_manifests_unknown_value_is_refused_as_too_new() {
        let newer = ENGINE_VERSION + 1;
        let src = with("[skills]\nlayout = \"from_the_future\"\nflag = [\"{skills_dir}\"]\n")
            .replace("min_engine = 2", &format!("min_engine = {newer}"));
        assert_eq!(
            Manifest::parse(&src),
            Err(ManifestError::EngineTooOld {
                required: newer,
                supported: ENGINE_VERSION
            })
        );
        // At this engine the same value is malformed.
        assert!(matches!(
            Manifest::parse(&src.replace(&format!("min_engine = {newer}"), "min_engine = 2")),
            Err(ManifestError::Parse(_))
        ));
    }

    /// ADR-0123: a manifest may say who serves its models; a provider in the wrong form refuses the manifest.
    #[test]
    fn a_provider_is_a_short_plain_id() {
        let p = |line: &str| Manifest::parse(&format!("{line}\n{}", with("")));
        assert_eq!(p("").unwrap().provider, "");
        assert_eq!(p("provider = \"anthropic\"").unwrap().provider, "anthropic");
        let long = "a".repeat(33);
        for bad in ["Anthropic", "open ai", "x/y", "\\u001b[2J", long.as_str()] {
            assert!(p(&format!("provider = \"{bad}\"")).is_err(), "{bad}");
        }
    }

    #[test]
    fn launch_options_are_read_in_order_and_harmless_by_default() {
        let src = format!("{SKIP}[[launch.option]]\nid = \"resume-last\"\nlabel = \"option-resume-last\"\nargs = [\"--continue\"]\n");
        let m = Manifest::parse(&with(&src)).unwrap();
        let ids: Vec<_> = m.launch.option.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["skip-permissions", "resume-last"]);
        assert!(
            m.launch_option("skip-permissions")
                .unwrap()
                .skips_permissions
        );
        assert!(!m.launch_option("resume-last").unwrap().skips_permissions);
        assert!(m.launch_option("other").is_none());
        assert!(Manifest::parse(&with("")).unwrap().launch.option.is_empty());
        // Declared as skipping permissions, the same flags load.
        for flag in ["--dangerously-skip-permissions", "--yolo", "--yolo-plus"] {
            assert!(
                Manifest::parse(&with(&SKIP.replace("--yes", flag))).is_ok(),
                "{flag}"
            );
        }
        assert!(!skips_permissions_flag("--yolonger") && !skips_permissions_flag("--continue"));
    }

    /// t-11427 (engine 45): `off_args` are read for a permission-skipping option and refused anywhere else.
    #[test]
    fn off_args_belong_to_a_skip_option_on_engine_45() {
        let ok = SKIP.replace(
            "skips_permissions = true",
            "skips_permissions = true\noff_args = [\"--no-yes\"]",
        );
        let engine = |n: u32| with(&ok).replace("min_engine = 2", &format!("min_engine = {n}"));
        let m = Manifest::parse(&engine(45)).unwrap();
        assert_eq!(
            m.launch_option("skip-permissions").unwrap().off_args,
            ["--no-yes"]
        );
        assert!(Manifest::parse(&engine(44)).is_err());
        for bad in [
            ok.replace("skips_permissions = true", "skips_permissions = false"),
            ok.replace("[\"--no-yes\"]", "[\" \"]"),
            ok.replace("[\"--no-yes\"]", "[\"--yolo\"]"),
            ok.replace("[\"--no-yes\"]", "[\"--dangerously-x\"]"),
        ] {
            assert!(
                Manifest::parse(&with(&bad).replace("min_engine = 2", "min_engine = 45")).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_bad_launch_option_is_refused() {
        for bad in [
            format!("{SKIP}{SKIP}"),
            SKIP.replace("skip-permissions\"", "Skip_Permissions\""),
            SKIP.replace("id = \"skip-permissions\"", "id = \"\""),
            SKIP.replace("[\"--yes\"]", "[]"),
            SKIP.replace("[\"--yes\"]", "[\" \"]"),
            SKIP.replace("option-skip-permissions", "Don't ask"),
            SKIP.replace("option-skip-permissions", ""),
            // A known "do not ask" flag declared as harmless.
            SKIP.replace("skips_permissions = true", "skips_permissions = false")
                .replace("--yes", "--dangerously-skip-permissions"),
            SKIP.replace("skips_permissions = true\n", "")
                .replace("--yes", "--yolo"),
            SKIP.replace("skips_permissions = true", "skips_permissions = false")
                .replace("--yes", "--yolo-plus"),
            SKIP.replace("skips_permissions = true", "skips_permissions = false")
                .replace("--yes", "--Dangerously-Bypass-Approvals-And-Sandbox"),
            format!("{SKIP}extra = 1\n"),
            (0..=MAX_LAUNCH_OPTIONS)
                .map(|i| SKIP.replace("\"skip-permissions\"", &format!("\"o{i}\"")))
                .collect::<String>(),
        ] {
            assert!(Manifest::parse(&with(&bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn credential_env_is_validated_and_read() {
        let with_env = |names: &str| {
            Manifest::parse(&format!(
                "{}\n[accounts]\nlogin = [\"k\", \"login\"]\ncredential_env = {names}\n",
                with("").replace("min_engine = 2", "min_engine = 4")
            ))
        };
        let ok = with_env("[\"K_TOKEN\", \"_K2\"]").unwrap();
        assert_eq!(ok.accounts.unwrap().credential_env, ["K_TOKEN", "_K2"]);
        assert!(Manifest::parse(&with("")).unwrap().accounts.is_none());
        let long = format!("[\"{}\"]", "A".repeat(MAX_CREDENTIAL_NAME + 1));
        let many = format!(
            "[{}]",
            (0..=MAX_CREDENTIAL_ENV)
                .map(|i| format!("\"N{i}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        for bad in [
            "[\"\"]",
            "[\"1A\"]",
            "[\"A=B\"]",
            "[\"A B\"]",
            "[\"A*\"]",
            "[\"$A\"]",
            "[\"PATH\"]",
            "[\"path\"]",
            "[\"AGORA_TOKEN\"]",
            "[\"CON\"]",
            "[\"nul\"]",
            "[\"Com1\"]",
            "[\"LPT9\"]",
            "[\"AUX\"]",
            "[\"A\", \"a\"]",
            "[\"\u{00e9}\"]",
            &long,
            &many,
        ] {
            assert!(with_env(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_login_on_a_descriptor_is_declared_for_a_login_name_only() {
        let with_fd = |engine: u32, fds: &str| {
            Manifest::parse(&format!(
                "{}\n[accounts]\nconfig_dir_env = \"K_HOME\"\ncredential_env = [\"K_TOKEN\", \"K_KEY\"]\ncredential_fd_env = {fds}\n",
                with("").replace("min_engine = 2", &format!("min_engine = {engine}"))
            ))
        };
        let ok = with_fd(25, "{ K_KEY = \"K_KEY_FILE_DESCRIPTOR\" }").unwrap();
        let accounts = ok.accounts.clone().unwrap();
        assert_eq!(
            accounts.credential_fd_env.into_iter().collect::<Vec<_>>(),
            [("K_KEY".to_string(), "K_KEY_FILE_DESCRIPTOR".to_string())]
        );
        // The node sets it, so the skills folder's variable may not be it (as with the login names).
        assert!(ok.skills_env_taken("k_key_file_descriptor"));
        assert!(with_fd(25, "{}")
            .unwrap()
            .accounts
            .unwrap()
            .credential_fd_env
            .is_empty());
        for (engine, bad) in [
            (24, "{ K_KEY = \"K_FD\" }"),
            (25, "{ OTHER = \"K_FD\" }"),
            (25, "{ k_key = \"K_FD\" }"),
            (25, "{ K_KEY = \"K_TOKEN\" }"),
            (25, "{ K_KEY = \"k_token\" }"),
            (25, "{ K_KEY = \"K_HOME\" }"),
            (25, "{ K_KEY = \"PATH\" }"),
            (25, "{ K_KEY = \"AGORA_FD\" }"),
            (25, "{ K_KEY = \"1FD\" }"),
            (25, "{ K_KEY = \"\" }"),
            (25, "{ K_KEY = \"K_FD\", K_TOKEN = \"k_fd\" }"),
            // t-6741: two logins on descriptors need engine 44, each with a variable of its own.
            (43, "{ K_KEY = \"K_FD\", K_TOKEN = \"K_FD2\" }"),
            (44, "{ K_KEY = \"K_FD\", K_TOKEN = \"K_FD\" }"),
        ] {
            assert!(with_fd(engine, bad).is_err(), "{engine} {bad}");
        }
        let two =
            with_fd(44, "{ K_KEY = \"K_FD\", K_TOKEN = \"K_FD2\" }").expect("two from engine 44");
        let accounts = two.accounts.unwrap();
        assert_eq!(accounts.credential_fd_env.len(), 2);
        // Without a preference, the kind's own order decides (`credential_env`: K_TOKEN, K_KEY), never the policy's; with one, it
        // wins when listed.
        assert_eq!(
            accounts.descriptor_login(&["K_TOKEN", "K_KEY"]),
            Some("K_TOKEN")
        );
        assert_eq!(
            accounts.descriptor_login(&["K_KEY", "K_TOKEN"]),
            Some("K_TOKEN")
        );
        let prefer = |fds: &str, first: &str| {
            with_fd(44, &format!("{fds}\ncredential_fd_first = \"{first}\""))
        };
        let preferring =
            prefer("{ K_KEY = \"K_FD\", K_TOKEN = \"K_FD2\" }", "K_KEY").expect("a preference");
        let accounts = preferring.accounts.unwrap();
        assert_eq!(
            accounts.descriptor_login(&["K_TOKEN", "K_KEY"]),
            Some("K_KEY")
        );
        assert_eq!(accounts.descriptor_login(&["K_TOKEN"]), Some("K_TOKEN"));
        assert_eq!(accounts.descriptor_login(&["OTHER"]), None);
        // It must be one of the descriptor logins, and needs engine 44.
        assert!(prefer("{ K_KEY = \"K_FD\" }", "K_TOKEN").is_err());
        assert!(with_fd(43, "{ K_KEY = \"K_FD\" }\ncredential_fd_first = \"K_KEY\"").is_err());
        // t-5253: a kind an adapter starts never declares one (the adapter does not pass the descriptor on).
        let acp = |extra: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 25\n\
                 [structured]\nacp = {{ argv = [\"k-acp\"] }}\n[accounts]\ncredential_env = [\"K_KEY\"]\n{extra}"
            ))
        };
        assert!(acp("").is_ok());
        assert!(acp("credential_fd_env = { K_KEY = \"K_FD\" }\n").is_err());
    }

    #[test]
    fn a_manifest_newer_than_this_engine_is_refused() {
        let newer = ENGINE_VERSION + 1;
        let src = with(SKIP).replace("min_engine = 2", &format!("min_engine = {newer}"));
        assert!(matches!(
            Manifest::parse(&src),
            Err(ManifestError::EngineTooOld {
                required,
                supported: ENGINE_VERSION
            }) if required == newer
        ));
    }

    /// ADR-0094: a kind is matched by its `[process] names`; one that lists none (a kind converted from the ACP registry) by its ACP
    /// program when that is a plain file name of its own, never a shell, an interpreter, a package runner or a path.
    #[test]
    fn a_kinds_program_names_come_from_its_names_else_its_own_acp_program() {
        let acp = |argv: &str, names: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n{names}\n[structured]\nacp = {{ argv = [{argv}] }}\n"
            ))
            .unwrap()
            .program_names()
        };
        assert_eq!(acp(r#""goose", "acp""#, ""), ["goose"]);
        assert_eq!(acp(r#""kiro-cli", "acp""#, ""), ["kiro-cli"]);
        assert_eq!(
            acp(r#""goose", "acp""#, "[process]\nnames = [\"goose-cli\"]"),
            ["goose-cli"]
        );
        for none in [
            r#""npx", "--yes", "x@1""#,
            r#""uvx", "x==1""#,
            r#""node", "x.js""#,
            r#""bash", "-c", "x""#,
            r#""./bin/agent""#,
            r#""C:\\x\\agent.exe""#,
        ] {
            assert!(acp(none, "").is_empty(), "{none}");
        }
    }

    #[test]
    fn proof_f450_display_names_cannot_control_the_users_terminal() {
        let control = Manifest::parse(&plain("[process]\nlaunch = [\"tool\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(
            &plain("[process]\nlaunch = [\"tool\"]\n")
                .replace("display_name = \"K\"", "display_name = \"clear\\u001B[2J\""),
        );
        println!("EXPECTED: a terminal-active display_name is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f451_terminal_launch_requires_a_real_program() {
        let control = Manifest::parse(&plain("[process]\nlaunch = [\"tool\", \"--ok\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain("[process]\nlaunch = [\"\"]\n"));
        println!("EXPECTED: an empty L1 launch program is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f452_adapter_commands_reject_unspawnable_arguments() {
        let control = Manifest::parse(&plain("[adapter]\ncommand = [\"tool\", \"--ok\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[adapter]\ncommand = [\"tool\", \"bad\\u0000arg\"]\n",
        ));
        println!("EXPECTED: an L3 adapter argv containing NUL is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f453_acp_commands_reject_unspawnable_arguments() {
        let control = Manifest::parse(&plain(
            "[structured]\nacp = { argv = [\"tool\", \"--ok\"] }\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[structured]\nacp = { argv = [\"tool\\u0000name\"] }\n",
        ));
        println!("EXPECTED: an L2 ACP argv containing NUL is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f454_resume_commands_reject_unspawnable_arguments() {
        let control = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"--resume\", \"{session_id}\"]\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"--resume\", \"{session_id}\\u0000\"]\n",
        ));
        println!("EXPECTED: a resume argv containing NUL is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn verify_f450_display_names_reject_terminal_layout_and_hidden_characters() {
        for escaped in ["\\u001B", "\\n", "\\t", "\\u202E", "\\u200B"] {
            let src = plain("[process]\nlaunch = [\"tool\"]\n").replace(
                "display_name = \"K\"",
                &format!("display_name = \"safe{escaped}name\""),
            );
            assert!(matches!(
                Manifest::parse(&src),
                Err(ManifestError::Invalid { field }) if field == "display_name"
            ));
        }
        let unicode = plain("[process]\nlaunch = [\"tool\"]\n")
            .replace("display_name = \"K\"", "display_name = \"Çözüm 工具\"");
        assert!(Manifest::parse(&unicode).is_ok());
        println!("FIX VERIFIED: F450 display names are visible inert text");
    }

    #[test]
    fn process_names_are_plain_file_names() {
        let with = |names: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\nnames = {names}\n"
            ))
        };
        for ok in [
            "[]",
            "[\"claude\"]",
            "[\"claude\", \"claude.exe\", \"wstack\"]",
        ] {
            assert!(with(ok).is_ok(), "{ok}");
        }
        let long = format!("[\"{}\"]", "a".repeat(MAX_PROCESS_NAME_BYTES + 1));
        let many = format!(
            "[{}]",
            (0..=MAX_PROCESS_NAMES)
                .map(|i| format!("\"n{i}\""))
                .collect::<Vec<_>>()
                .join(", ")
        );
        for bad in [
            "[\"\"]",
            "[\"bin/claude\"]",
            "[\"a\\\\b\"]",
            "[\"two words\"]",
            "[\"cl\\u001baude\"]",
            "[\"cl\\u202eaude\"]",
            "[\"..\"]",
            long.as_str(),
            many.as_str(),
        ] {
            assert!(
                matches!(with(bad), Err(ManifestError::Invalid { field }) if field == "process.names"),
                "{bad}"
            );
        }
    }

    #[test]
    fn verify_f451_terminal_argv_rejects_bad_programs_and_nul_but_keeps_empty_args() {
        for launch in [
            "[\"\"]",
            "[\"tool\\u0000\"]",
            "[\"tool\", \"bad\\u0000arg\"]",
        ] {
            let src = plain(&format!("[process]\nlaunch = {launch}\n"));
            assert!(matches!(
                Manifest::parse(&src),
                Err(ManifestError::Invalid { field }) if field == "process.launch"
            ));
        }
        assert!(Manifest::parse(&plain("[process]\nlaunch = [\"tool\", \"\"]\n")).is_ok());
        assert!(Manifest::parse(&plain("[structured]\nacp = { argv = [\"tool\"] }\n")).is_ok());
        println!(
            "FIX VERIFIED: F451 L1 launch argv is spawnable without rejecting empty arguments"
        );
    }

    #[test]
    fn verify_f452_adapter_argv_rejects_empty_program_and_nul_at_every_position() {
        for command in [
            "[]",
            "[\"\"]",
            "[\"tool\\u0000\"]",
            "[\"tool\", \"bad\\u0000arg\"]",
        ] {
            let src = plain(&format!("[adapter]\ncommand = {command}\n"));
            assert!(matches!(
                Manifest::parse(&src),
                Err(ManifestError::Invalid { field }) if field == "adapter.command"
            ));
        }
        assert!(Manifest::parse(&plain("[adapter]\ncommand = [\"tool\", \"\"]\n")).is_ok());
        println!("FIX VERIFIED: F452 L3 adapter argv is spawnable");
    }

    #[test]
    fn verify_f453_acp_argv_rejects_empty_program_and_nul_at_every_position() {
        for argv in [
            "[]",
            "[\"\"]",
            "[\"tool\\u0000\"]",
            "[\"tool\", \"bad\\u0000arg\"]",
        ] {
            let src = plain(&format!("[structured]\nacp = {{ argv = {argv} }}\n"));
            assert!(matches!(
                Manifest::parse(&src),
                Err(ManifestError::Invalid { field }) if field == "structured.acp.argv"
            ));
        }
        assert!(
            Manifest::parse(&plain("[structured]\nacp = { argv = [\"tool\", \"\"] }\n")).is_ok()
        );
        println!("FIX VERIFIED: F453 L2 ACP argv is spawnable");
    }

    #[test]
    fn verify_f454_every_resume_argv_rejects_nul_and_valid_empty_args_remain() {
        let main = plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"\", \"{session_id}\"]\n",
        );
        assert!(Manifest::parse(&main).is_ok());
        let bad_main = main.replace("{session_id}", "{session_id}\\u0000");
        assert!(matches!(
            Manifest::parse(&bad_main),
            Err(ManifestError::Invalid { field }) if field == "resume.argv"
        ));

        let bad_fresh = plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"{session_id}\"]\nfresh_argv = [\"tool\", \"{session_id}\\u0000\"]\n",
        );
        assert!(matches!(
            Manifest::parse(&bad_fresh),
            Err(ManifestError::Invalid { field }) if field == "resume.fresh_argv"
        ));

        let bad_continue = plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"{session_id}\"]\ncontinue_argv = [\"tool\", \"bad\\u0000arg\", \"{session_id}\", \"{continue}\"]\ncontinue = \"carry on\"\n",
        );
        assert!(matches!(
            Manifest::parse(&bad_continue),
            Err(ManifestError::Invalid { field }) if field == "resume.continue_argv"
        ));
        println!("FIX VERIFIED: F454 resume, fresh, and continue argv are spawnable");
    }

    #[test]
    fn proof_f455_session_id_arguments_reject_nul() {
        let control = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[session]\nid_args = [\"--session-id\", \"{session_id}\"]\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[session]\nid_args = [\"--session-id\", \"{session_id}\\u0000\"]\n",
        ));
        println!("EXPECTED: session id argv containing NUL is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f456_terminal_environment_rejects_unspawnable_values() {
        let control = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\nenv = { OK = \"value\" }\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\nenv = { OK = \"bad\\u0000value\" }\n",
        ));
        println!("EXPECTED: L1 environment values containing NUL are rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f457_adapter_environment_rejects_unspawnable_names() {
        let control = Manifest::parse(&plain(
            "[adapter]\ncommand = [\"tool\"]\nenv = { OK = \"value\" }\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[adapter]\ncommand = [\"tool\"]\nenv = { \"BAD=NAME\" = \"value\" }\n",
        ));
        println!("EXPECTED: L3 environment names containing '=' are rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f458_acp_environment_rejects_unspawnable_values() {
        let control = Manifest::parse(&plain(
            "[structured.acp]\nargv = [\"tool\"]\nenv = { OK = \"value\" }\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[structured.acp]\nargv = [\"tool\"]\nenv = { OK = \"bad\\u0000value\" }\n",
        ));
        println!("EXPECTED: L2 environment values containing NUL are rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f459_mcp_cli_flags_reject_unspawnable_arguments() {
        let control = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"cli_flag\"\nflag = [\"--mcp\", \"{socket}\"]\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"cli_flag\"\nflag = [\"--mcp\\u0000\"]\n",
        ));
        println!("EXPECTED: MCP argv additions containing NUL are rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn verify_f455_session_id_argv_rejects_nul_but_keeps_empty_arguments() {
        for args in [
            "[\"bad\\u0000\", \"{session_id}\"]",
            "[\"--id\", \"{session_id}\\u0000\"]",
        ] {
            let src = plain(&format!(
                "[process]\nlaunch = [\"tool\"]\n[session]\nid_args = {args}\n"
            ));
            assert!(
                matches!(Manifest::parse(&src), Err(ManifestError::Invalid { field }) if field == "session")
            );
        }
        assert!(Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[session]\nid_args = [\"--id\", \"\", \"{session_id}\"]\n"
        ))
        .is_ok());
        println!("FIX VERIFIED: F455 session id argv cannot fail at OS spawn");
    }

    #[test]
    fn verify_f456_terminal_environment_rejects_bad_names_and_values() {
        for env in [
            "{ \"\" = \"v\" }",
            "{ \"BAD=NAME\" = \"v\" }",
            "{ \"BAD\\u0000NAME\" = \"v\" }",
            "{ OK = \"bad\\u0000value\" }",
        ] {
            let src = plain(&format!("[process]\nlaunch = [\"tool\"]\nenv = {env}\n"));
            assert!(
                matches!(Manifest::parse(&src), Err(ManifestError::Invalid { field }) if field == "process.env")
            );
        }
        assert!(Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\nenv = { OK = \"\" }\n"
        ))
        .is_ok());
        println!("FIX VERIFIED: F456 L1 environment is spawnable");
    }

    #[test]
    fn verify_f457_adapter_environment_rejects_bad_names_and_values() {
        for env in ["{ \"BAD=NAME\" = \"v\" }", "{ OK = \"bad\\u0000value\" }"] {
            let src = plain(&format!("[adapter]\ncommand = [\"tool\"]\nenv = {env}\n"));
            assert!(
                matches!(Manifest::parse(&src), Err(ManifestError::Invalid { field }) if field == "adapter.env")
            );
        }
        assert!(Manifest::parse(&plain(
            "[adapter]\ncommand = [\"tool\"]\nenv = { OK = \"v\" }\n"
        ))
        .is_ok());
        println!("FIX VERIFIED: F457 L3 environment is spawnable");
    }

    #[test]
    fn verify_f458_acp_environment_rejects_bad_names_and_values() {
        for env in ["{ \"BAD=NAME\" = \"v\" }", "{ OK = \"bad\\u0000value\" }"] {
            let src = plain(&format!(
                "[structured.acp]\nargv = [\"tool\"]\nenv = {env}\n"
            ));
            assert!(
                matches!(Manifest::parse(&src), Err(ManifestError::Invalid { field }) if field == "structured.acp.env")
            );
        }
        assert!(Manifest::parse(&plain(
            "[structured.acp]\nargv = [\"tool\"]\nenv = { OK = \"v\" }\n"
        ))
        .is_ok());
        println!("FIX VERIFIED: F458 L2 environment is spawnable");
    }

    #[test]
    fn verify_f459_mcp_cli_flags_reject_nul_but_keep_empty_arguments() {
        for flags in ["[\"bad\\u0000\"]", "[\"--mcp\", \"bad\\u0000arg\"]"] {
            let src = plain(&format!(
                "[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"cli_flag\"\nflag = {flags}\n"
            ));
            assert!(
                matches!(Manifest::parse(&src), Err(ManifestError::Invalid { field }) if field == "mcp")
            );
        }
        assert!(Manifest::parse(&plain("[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"cli_flag\"\nflag = [\"--mcp\", \"\"]\n")).is_ok());
        println!("FIX VERIFIED: F459 MCP argv additions are spawnable");
    }

    #[test]
    fn proof_f460_mcp_environment_rejects_unspawnable_entries() {
        let control = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"env\"\n[mcp.env]\nOK = \"value\"\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"env\"\n[mcp.env]\n\"BAD=NAME\" = \"value\"\n",
        ));
        println!("EXPECTED: MCP environment names containing '=' are rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f461_mcp_paths_reject_nul() {
        let control = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"config_file\"\npath = \".mcp.json\"\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"config_file\"\npath = \"bad\\u0000.json\"\n",
        ));
        println!("EXPECTED: an MCP config path containing NUL is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f462_manifest_kinds_fit_the_visible_approval_identity() {
        let control = Manifest::parse(&plain("[process]\nlaunch = [\"tool\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(
            &plain("[process]\nlaunch = [\"tool\"]\n")
                .replace("kind = \"k\"", &format!("kind = \"{}\"", "k".repeat(65))),
        );
        println!("EXPECTED: a kind longer than the 64-character approval identity is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f463_engine_versions_start_at_one() {
        let control = Manifest::parse(&plain("[process]\nlaunch = [\"tool\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(
            &plain("[process]\nlaunch = [\"tool\"]\n").replace("min_engine = 1", "min_engine = 0"),
        );
        println!("EXPECTED: engine version zero is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f464_terminal_manifests_need_a_launch_command() {
        let control = Manifest::parse(&plain("[process]\nlaunch = [\"tool\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n",
        );
        println!("EXPECTED: a terminal manifest without process.launch is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn verify_f460_mcp_environment_is_spawnable() {
        let src = |entry: &str| {
            plain(&format!(
                "[process]\nlaunch = [\"tool\"]\n[mcp]\nmethod = \"env\"\n[mcp.env]\n{entry}\n"
            ))
        };
        for entry in [
            "\"\" = \"v\"",
            "\"BAD=NAME\" = \"v\"",
            "\"BAD\\u0000NAME\" = \"v\"",
            "OK = \"bad\\u0000value\"",
        ] {
            assert!(
                matches!(Manifest::parse(&src(entry)), Err(ManifestError::Invalid { field }) if field == "mcp")
            );
        }
        assert!(Manifest::parse(&src("OK = \"\"")).is_ok());
        println!("FIX VERIFIED: F460 MCP environment entries are spawnable");
    }

    #[test]
    fn verify_f461_mcp_file_paths_reject_nul_and_empty_values() {
        let manifest =
            |tail: &str| plain(&format!("[process]\nlaunch = [\"tool\"]\n[mcp]\n{tail}"));
        for tail in [
            "method = \"config_file\"\npath = \"bad\\u0000.json\"\n",
            "method = \"cli_flag\"\npath = \"bad\\u0000.json\"\nflag = [\"--mcp\"]\n",
            "method = \"cli_flag\"\npath = \"\"\nflag = [\"--mcp\"]\n",
        ] {
            assert!(
                matches!(Manifest::parse(&manifest(tail)), Err(ManifestError::Invalid { field }) if field == "mcp")
            );
        }
        assert!(Manifest::parse(&manifest(
            "method = \"config_file\"\npath = \".mcp.json\"\n"
        ))
        .is_ok());
        assert!(Manifest::parse(&manifest("method = \"cli_flag\"\nflag = [\"--mcp\"]\n")).is_ok());
        println!("FIX VERIFIED: F461 MCP file paths are usable OS paths");
    }

    #[test]
    fn verify_f462_kind_length_boundary() {
        let manifest = |len| {
            plain("[process]\nlaunch = [\"tool\"]\n")
                .replace("kind = \"k\"", &format!("kind = \"{}\"", "k".repeat(len)))
        };
        assert!(Manifest::parse(&manifest(MAX_KIND_BYTES)).is_ok());
        assert!(
            matches!(Manifest::parse(&manifest(MAX_KIND_BYTES + 1)), Err(ManifestError::Invalid { field }) if field == "kind")
        );
        println!("FIX VERIFIED: F462 kind ids fit their 64-character contract");
    }

    #[test]
    fn verify_f463_engine_version_lower_and_upper_boundaries() {
        let manifest = |engine| {
            plain("[process]\nlaunch = [\"tool\"]\n")
                .replace("min_engine = 1", &format!("min_engine = {engine}"))
        };
        assert!(
            matches!(Manifest::parse(&manifest(0)), Err(ManifestError::Invalid { field }) if field == "min_engine")
        );
        assert!(Manifest::parse(&manifest(1)).is_ok());
        assert!(Manifest::parse(&manifest(ENGINE_VERSION)).is_ok());
        assert!(matches!(
            Manifest::parse(&manifest(ENGINE_VERSION + 1)),
            Err(ManifestError::EngineTooOld { .. })
        ));
        println!("FIX VERIFIED: F463 engine versions begin at one");
    }

    #[test]
    fn verify_f464_only_structured_manifests_may_omit_terminal_launch() {
        assert!(
            matches!(Manifest::parse(&plain("")), Err(ManifestError::Invalid { field }) if field == "process.launch")
        );
        assert!(Manifest::parse(&plain("[adapter]\ncommand = [\"tool\"]\n")).is_ok());
        assert!(Manifest::parse(&plain("[structured]\nacp = { argv = [\"tool\"] }\n")).is_ok());
        assert!(Manifest::parse(&plain("[process]\nlaunch = [\"tool\"]\n")).is_ok());
        println!("FIX VERIFIED: F464 terminal manifests name a launch command");
    }

    #[test]
    fn proof_f465_kind_ids_start_with_an_alphanumeric_character() {
        let control = Manifest::parse(&plain("[process]\nlaunch = [\"tool\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(
            &plain("[process]\nlaunch = [\"tool\"]\n").replace("kind = \"k\"", "kind = \"-kind\""),
        );
        println!("EXPECTED: a kind beginning with punctuation is rejected");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f466_terminal_programs_are_not_whitespace() {
        let control = Manifest::parse(&plain("[process]\nlaunch = [\"tool\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain("[process]\nlaunch = [\"   \"]\n"));
        let spawnable = std::process::Command::new("   ").status().is_ok();
        println!("EXPECTED: a whitespace-only L1 program is rejected");
        println!(
            "ACTUAL: accepted = {}, OS spawned = {spawnable}",
            actual.is_ok()
        );
        if actual.is_ok() && !spawnable {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f467_adapter_programs_are_not_whitespace() {
        let control = Manifest::parse(&plain("[adapter]\ncommand = [\"tool\"]\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain("[adapter]\ncommand = [\" \"]\n"));
        let spawnable = std::process::Command::new(" ").status().is_ok();
        println!("EXPECTED: a whitespace-only L3 program is rejected");
        println!(
            "ACTUAL: accepted = {}, OS spawned = {spawnable}",
            actual.is_ok()
        );
        if actual.is_ok() && !spawnable {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f468_acp_programs_are_not_whitespace() {
        let control = Manifest::parse(&plain("[structured]\nacp = { argv = [\"tool\"] }\n"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain("[structured]\nacp = { argv = [\"\\t\"] }\n"));
        let spawnable = std::process::Command::new("\t").status().is_ok();
        println!("EXPECTED: a whitespace-only L2 program is rejected");
        println!(
            "ACTUAL: accepted = {}, OS spawned = {spawnable}",
            actual.is_ok()
        );
        if actual.is_ok() && !spawnable {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f469_resume_programs_are_not_whitespace() {
        let control = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"{session_id}\"]\n",
        ));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"  \", \"{session_id}\"]\n",
        ));
        let spawnable = std::process::Command::new("  ").status().is_ok();
        println!("EXPECTED: a whitespace-only resume program is rejected");
        println!(
            "ACTUAL: accepted = {}, OS spawned = {spawnable}",
            actual.is_ok()
        );
        if actual.is_ok() && !spawnable {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn verify_f465_kind_id_start_boundary() {
        let manifest = |kind: &str| {
            plain("[process]\nlaunch = [\"tool\"]\n")
                .replace("kind = \"k\"", &format!("kind = \"{kind}\""))
        };
        for valid in ["k", "0", "0-kind", "kind-"] {
            assert!(Manifest::parse(&manifest(valid)).is_ok(), "{valid}");
        }
        for invalid_kind in ["-kind", "--", "_kind"] {
            assert!(
                matches!(Manifest::parse(&manifest(invalid_kind)), Err(ManifestError::Invalid { field }) if field == "kind")
            );
        }
        println!("FIX VERIFIED: F465 kind ids start with a lowercase letter or digit");
    }

    #[test]
    fn verify_f466_terminal_program_boundary() {
        for program in [" ", "\\t", "  \\t  "] {
            let src = plain(&format!("[process]\nlaunch = [\"{program}\"]\n"));
            assert!(
                matches!(Manifest::parse(&src), Err(ManifestError::Invalid { field }) if field == "process.launch")
            );
        }
        assert!(Manifest::parse(&plain("[process]\nlaunch = [\"tool\", \"   \"]\n")).is_ok());
        println!("FIX VERIFIED: F466 L1 command names a real program");
    }

    #[test]
    fn verify_f467_adapter_program_boundary() {
        for program in [" ", "\\t", "  \\t  "] {
            let src = plain(&format!("[adapter]\ncommand = [\"{program}\"]\n"));
            assert!(
                matches!(Manifest::parse(&src), Err(ManifestError::Invalid { field }) if field == "adapter.command")
            );
        }
        assert!(Manifest::parse(&plain("[adapter]\ncommand = [\"tool\", \"   \"]\n")).is_ok());
        println!("FIX VERIFIED: F467 L3 command names a real program");
    }

    #[test]
    fn verify_f468_acp_program_boundary() {
        for program in [" ", "\\t", "  \\t  "] {
            let src = plain(&format!(
                "[structured]\nacp = {{ argv = [\"{program}\"] }}\n"
            ));
            assert!(
                matches!(Manifest::parse(&src), Err(ManifestError::Invalid { field }) if field == "structured.acp.argv")
            );
        }
        assert!(Manifest::parse(&plain(
            "[structured]\nacp = { argv = [\"tool\", \"   \"] }\n"
        ))
        .is_ok());
        println!("FIX VERIFIED: F468 L2 command names a real program");
    }

    #[test]
    fn verify_f469_every_resume_program_boundary() {
        let main =
            plain("[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\" \", \"{session_id}\"]\n");
        assert!(
            matches!(Manifest::parse(&main), Err(ManifestError::Invalid { field }) if field == "resume.argv")
        );
        let fresh = plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"{session_id}\"]\nfresh_argv = [\"\\t\", \"{session_id}\"]\n",
        );
        assert!(
            matches!(Manifest::parse(&fresh), Err(ManifestError::Invalid { field }) if field == "resume.fresh_argv")
        );
        let carry = plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"{session_id}\"]\ncontinue_argv = [\"  \", \"{session_id}\", \"{continue}\"]\ncontinue = \"carry on\"\n",
        );
        assert!(
            matches!(Manifest::parse(&carry), Err(ManifestError::Invalid { field }) if field == "resume.continue_argv")
        );
        let valid = plain(
            "[process]\nlaunch = [\"tool\"]\n[resume]\nargv = [\"tool\", \"\", \"{session_id}\"]\n",
        );
        assert!(Manifest::parse(&valid).is_ok());
        println!("FIX VERIFIED: F469 every resume command names a real program");
    }

    #[test]
    fn proof_f447_launch_options_require_the_engine_that_understands_them() {
        let control = Manifest::parse(&with(SKIP));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&with(SKIP).replace("min_engine = 2", "min_engine = 1"));
        println!("EXPECTED: min_engine 1 refuses launch.option");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f448_launch_settings_require_the_engine_that_understands_them() {
        let control = Manifest::parse(&with(MODEL).replace("min_engine = 2", "min_engine = 3"));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&with(MODEL).replace("min_engine = 2", "min_engine = 1"));
        println!("EXPECTED: min_engine 1 refuses launch.setting");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn proof_f449_credential_env_requires_the_engine_that_understands_it() {
        let manifest = |engine| {
            with("").replace("min_engine = 2", &format!("min_engine = {engine}"))
                + "\n[accounts]\nlogin = [\"k\", \"login\"]\ncredential_env = [\"K_TOKEN\"]\n"
        };
        let control = Manifest::parse(&manifest(4));
        assert!(control.is_ok());
        println!("CONTROL OK");
        let actual = Manifest::parse(&manifest(1));
        println!("EXPECTED: min_engine 1 refuses accounts.credential_env");
        println!("ACTUAL: accepted = {}", actual.is_ok());
        if actual.is_ok() {
            println!("PROBLEM CONFIRMED");
        } else {
            println!("PROBLEM NOT REPRODUCED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn verify_f447_launch_option_engine_floor_and_plain_engine_one_manifest() {
        assert!(Manifest::parse(&with("").replace("min_engine = 2", "min_engine = 1")).is_ok());
        let zero = with(SKIP).replace("min_engine = 2", "min_engine = 0");
        assert!(
            matches!(Manifest::parse(&zero), Err(ManifestError::Invalid { field }) if field == "min_engine")
        );
        let one = with(SKIP).replace("min_engine = 2", "min_engine = 1");
        assert!(
            matches!(Manifest::parse(&one), Err(ManifestError::Invalid { field }) if field == "launch.option")
        );
        assert!(Manifest::parse(&with(SKIP)).is_ok());
        println!("FIX VERIFIED: F447 launch options require engine 2 or newer");
    }

    #[test]
    fn verify_f448_launch_setting_engine_floor_boundaries() {
        for engine in [1, 2] {
            let src = with(MODEL).replace("min_engine = 2", &format!("min_engine = {engine}"));
            assert!(matches!(
                Manifest::parse(&src),
                Err(ManifestError::Invalid { field }) if field == "launch.setting"
            ));
        }
        let engine_three = with(MODEL).replace("min_engine = 2", "min_engine = 3");
        assert!(Manifest::parse(&engine_three).is_ok());
        println!("FIX VERIFIED: F448 launch settings require engine 3 or newer");
    }

    #[test]
    fn verify_f449_credential_engine_floor_and_empty_credential_list() {
        let manifest = |engine, names| {
            with("").replace("min_engine = 2", &format!("min_engine = {engine}"))
                + &format!("\n[accounts]\nlogin = [\"k\", \"login\"]\ncredential_env = {names}\n")
        };
        assert!(Manifest::parse(&manifest(1, "[]")).is_ok());
        for engine in [1, 3] {
            assert!(matches!(
                Manifest::parse(&manifest(engine, "[\"K_TOKEN\"]")),
                Err(ManifestError::Invalid { field }) if field == "accounts.credential_env"
            ));
        }
        assert!(Manifest::parse(&manifest(4, "[\"K_TOKEN\"]")).is_ok());
        println!("FIX VERIFIED: F449 credential declarations require engine 4 or newer");
    }

    /// ADR-0101: `[structured] allow_always = false` switches the always answer off for a kind, and needs engine 6.
    #[test]
    fn allow_always_switches_the_offer_off_and_needs_engine_six() {
        let acp = |engine: u32, extra: &str| {
            format!("kind = \"k-acp\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[structured]\nacp = {{ argv = [\"k\", \"acp\"] }}\n{extra}")
        };
        let on = Manifest::parse(&acp(1, "")).expect("plain acp kind");
        assert!(on
            .structured
            .as_ref()
            .is_some_and(Structured::offers_always));
        let off = Manifest::parse(&acp(6, "allow_always = false\n")).expect("switched off");
        assert!(!off
            .structured
            .as_ref()
            .is_some_and(Structured::offers_always));
        assert!(matches!(
            Manifest::parse(&acp(5, "allow_always = false\n")),
            Err(ManifestError::Invalid { .. })
        ));
    }

    const EFFORT: &str = "[[launch.setting]]\nid = \"effort\"\nlabel = \"setting-effort\"\nargs = [\"-c\", \"model_reasoning_effort=\\\"{value}\\\"\"]\nvalues = [\"low\", \"high\"]\ndefault = \"low\"\n";
    const MODEL: &str = "[[launch.setting]]\nid = \"model\"\nlabel = \"setting-model\"\nargs = [\"--model\", \"{value}\"]\n";

    #[test]
    fn launch_settings_put_a_checked_value_into_one_argument() {
        // ADR-0066.
        let src = with(&format!("{EFFORT}{MODEL}")).replace("min_engine = 2", "min_engine = 3");
        let m = Manifest::parse(&src).unwrap();
        let effort = m.launch_setting("effort").unwrap();
        assert_eq!(
            effort.args_for("high").unwrap(),
            ["-c", "model_reasoning_effort=\"high\""]
        );
        assert_eq!(effort.args_for("medium"), None, "not listed");
        let model = m.launch_setting("model").unwrap();
        assert_eq!(
            model.args_for("gpt-6.1-sol").unwrap(),
            ["--model", "gpt-6.1-sol"]
        );
        // A value can never become a flag, another argument, or break out of a quoted template.
        for bad in [
            "",
            "-x",
            "--dangerously-skip-permissions",
            "a b",
            "a\"b",
            "a=b",
            "a;b",
            "a\nb",
            &"x".repeat(129),
        ] {
            assert_eq!(model.args_for(bad), None, "{bad:?}");
        }
        assert!(m.launch_setting("mode").is_none());
    }

    #[test]
    fn a_launch_setting_that_could_be_misused_is_refused() {
        let field = |src: &str| match Manifest::parse(
            &with(src).replace("min_engine = 2", "min_engine = 3"),
        ) {
            Err(ManifestError::Invalid { field }) => field,
            other => panic!("{other:?}"),
        };
        // No `{value}` in its arguments, a flag that skips permissions, a listed value that is not a plain token, a default that is
        // not listed, a duplicate id, and an id an option already has.
        assert_eq!(
            field(&MODEL.replace("{value}", "x")),
            "launch.setting[0].args"
        );
        assert_eq!(
            field(&MODEL.replace("\"--model\", ", "\"--dangerously-skip-permissions\", ")),
            "launch.setting[0].args"
        );
        assert_eq!(
            field(&EFFORT.replace("\"high\"]", "\"-high\"]")),
            "launch.setting[0].values"
        );
        assert_eq!(
            field(&EFFORT.replace("default = \"low\"", "default = \"max\"")),
            "launch.setting[0].default"
        );
        assert_eq!(field(&format!("{MODEL}{MODEL}")), "launch.setting[1].id");
        let clash = format!(
            "{SKIP}{}",
            MODEL.replace("\"model\"", "\"skip-permissions\"")
        );
        assert_eq!(field(&clash), "launch.setting[0].id");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod usage_tests {
    use super::*;

    fn with(file: &str) -> String {
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\n[usage]\nsource = \"file\"\n[usage.file]\n{file}"
        )
    }

    const GOOD: &str = "glob = \"{home}/.k/*/*.jsonl\"\ncwd = \"cwd\"\nmodel = \"m\"\ninput = \"i\"\noutput = \"o\"\nmode = \"delta\"\n";

    const QUOTA: &str =
        "[[quota.window]]\npercent = \"a.used\"\nminutes = \"a.len\"\nresets = \"a.at\"\n";

    fn quota(min_engine: u32, usage: bool, tail: &str) -> String {
        let head = format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {min_engine}\n[process]\nlaunch = [\"k\"]\n"
        );
        let u = if usage {
            format!("[usage]\nsource = \"file\"\n[usage.file]\n{GOOD}")
        } else {
            String::new()
        };
        format!("{head}{u}[quota]\n{tail}")
    }

    /// t-12333: `[usage.file] session` and `copy` need engine 50 (an older node refuses unknown keys) and a path.
    #[test]
    fn usage_session_and_copy_need_engine_50() {
        let at = |engine: u32, extra: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n\
                 [usage]\nsource = \"file\"\n[usage.file]\n{GOOD}{extra}"
            ))
        };
        let both = "session = \"session_id\"\ncopy = \"forkedFrom\"\n";
        let u = at(50, both).unwrap().usage.unwrap().file.unwrap();
        assert_eq!(
            (u.session.as_deref(), u.copy.as_deref()),
            (Some("session_id"), Some("forkedFrom"))
        );
        assert!(at(49, both).is_err());
        assert!(at(49, "session = \"s\"\n").is_err());
        assert!(at(49, "copy = \"c\"\n").is_err());
        assert!(at(50, "session = \"\"\n").is_err());
        assert!(at(50, "copy = \"\"\n").is_err());
        // Negative control: neither key, any engine.
        assert!(at(1, "").is_ok());
    }

    /// ADR-0021: `[usage.model_map]` is read and bounded; an id it does not list is reported as given.
    #[test]
    fn a_model_map_is_read_and_bounded() {
        let m = Manifest::parse(&format!(
            "{}[usage.model_map]\n\"big-1\" = \"example/big-1-2026\"\n",
            with(GOOD)
        ))
        .unwrap();
        let u = m.usage.unwrap();
        assert_eq!(u.catalog_model("big-1"), "example/big-1-2026");
        assert_eq!(u.catalog_model("other"), "other");
        // Negative control: no map, nothing changes.
        assert!(Manifest::parse(&with(GOOD))
            .unwrap()
            .usage
            .unwrap()
            .model_map
            .is_empty());
        let long = "x".repeat(MAX_MODEL_ID + 1);
        for bad in [
            "\"a\" = \"no-provider\"".to_string(),
            "\"a\" = \"/m\"".to_string(),
            "\"a\" = \"p/\"".to_string(),
            "\"a\" = \"p/m/x\"".to_string(),
            "\"a b\" = \"p/m\"".to_string(),
            "\"\" = \"p/m\"".to_string(),
            "\"a\" = \"p/m\\n\"".to_string(),
            format!("\"{long}\" = \"p/m\""),
            format!("\"a\" = \"p/{long}\""),
        ] {
            let text = format!("{}[usage.model_map]\n{bad}\n", with(GOOD));
            assert!(Manifest::parse(&text).is_err(), "{bad}");
        }
        let many: String = (0..=MAX_MODEL_MAP)
            .map(|i| format!("\"m{i}\" = \"p/m{i}\"\n"))
            .collect();
        assert!(Manifest::parse(&format!("{}[usage.model_map]\n{many}", with(GOOD))).is_err());
        let enough: String = (0..MAX_MODEL_MAP)
            .map(|i| format!("\"m{i}\" = \"p/m{i}\"\n"))
            .collect();
        assert!(Manifest::parse(&format!("{}[usage.model_map]\n{enough}", with(GOOD))).is_ok());
    }

    /// ADR-0091 step 4: `[status_line]` needs engine 10, a known format, a flag with `{settings_file}` (the same as `[hooks] flag`
    /// when both are there), 1 to 4 windows of plain dotted paths and a sane length, and a user-level settings place that does not climb.
    #[test]
    fn a_status_line_reporter_is_validated() {
        const W: &str = "[[status_line.window]]\npercent = \"rate_limits.five_hour.used_percentage\"\nresets = \"rate_limits.five_hour.resets_at\"\nminutes = 300\n";
        const S: &str = "[status_line]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{settings_file}\"]\nconfig_dir_env = \"CLAUDE_CONFIG_DIR\"\nconfig_dir = \"~/.claude\"\nuser_settings = \"settings.json\"\n";
        let m = |engine: u32, body: &str| {
            format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n{body}")
        };
        let ok = Manifest::parse(&m(10, &format!("{S}{W}"))).unwrap();
        let s = ok.status_line.unwrap();
        assert_eq!((s.window.len(), s.window[0].minutes), (1, 300));
        // Hooks beside it with the same flag (one file holds both).
        let hooks = "[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\n";
        assert!(Manifest::parse(&m(10, &format!("{hooks}{S}{W}"))).is_ok());
        let field = |r: Result<Manifest, ManifestError>| match r {
            Err(ManifestError::Invalid { field }) => field,
            other => panic!("{other:?}"),
        };
        for (text, want, why) in [
            (
                m(9, &format!("{S}{W}")),
                "status_line.min_engine",
                "engine below 10",
            ),
            (
                m(
                    10,
                    &format!("{}{W}", S.replace("claude_settings_json", "other")),
                ),
                "status_line.format",
                "format",
            ),
            (
                m(
                    10,
                    &format!("{}{W}", S.replace("{settings_file}", "{file}")),
                ),
                "status_line.flag",
                "flag",
            ),
            (
                m(
                    10,
                    &format!("{}{S}{W}", hooks.replace("--settings", "--hooks")),
                ),
                "status_line.flag",
                "not the hooks' flag",
            ),
            (m(10, S), "status_line.window", "no window"),
            (
                m(10, &format!("{S}{}", W.repeat(5))),
                "status_line.window",
                "five windows",
            ),
            (
                m(
                    10,
                    &format!("{S}{}", W.replace("used_percentage", "used percentage")),
                ),
                "status_line.window",
                "a space",
            ),
            (
                m(
                    10,
                    &format!("{S}{}", W.replace("five_hour.used", "five_hour..used")),
                ),
                "status_line.window",
                "empty key",
            ),
            (
                m(
                    10,
                    &format!(
                        "{S}{}",
                        W.replace("$", "")
                            .replace("rate_limits.five_hour.resets_at", "$(id)")
                    ),
                ),
                "status_line.window",
                "shell",
            ),
            (
                m(10, &format!("{S}{}", W.replace("300", "0"))),
                "status_line.window",
                "zero minutes",
            ),
            (
                m(10, &format!("{S}{}", W.replace("300", "600000"))),
                "status_line.window",
                "over a year",
            ),
            (
                m(10, &format!("{}{W}", S.replace("~/.claude", "~/../etc"))),
                "status_line.user_settings",
                "climbs",
            ),
            (
                m(10, &format!("{}{W}", S.replace("~/.claude", "rel/dir"))),
                "status_line.user_settings",
                "relative",
            ),
            (
                m(
                    10,
                    &format!("{}{W}", S.replace("settings.json", "../settings.json")),
                ),
                "status_line.user_settings",
                "file climbs",
            ),
            (
                m(
                    10,
                    &format!("{}{W}", S.replace("CLAUDE_CONFIG_DIR", "claude dir")),
                ),
                "status_line.user_settings",
                "variable",
            ),
            (
                m(
                    10,
                    &format!(
                        "{}{W}",
                        S.replace("user_settings = \"settings.json\"\n", "")
                    ),
                ),
                "status_line.user_settings",
                "no file",
            ),
        ] {
            assert_eq!(field(Manifest::parse(&text)), want, "{why}");
        }
        // No settings place at all is fine: nothing is chained.
        let bare = S
            .replace("config_dir_env = \"CLAUDE_CONFIG_DIR\"\n", "")
            .replace("config_dir = \"~/.claude\"\n", "")
            .replace("user_settings = \"settings.json\"\n", "");
        assert!(Manifest::parse(&m(10, &format!("{bare}{W}"))).is_ok());
    }

    /// ADR-0091: `[quota]` is for a kind with `[usage.file]`, needs `min_engine` 5, and its paths are checked.
    #[test]
    fn a_quota_mapping_is_validated() {
        let m = Manifest::parse(&quota(5, true, QUOTA)).unwrap();
        let w = &m.quota.unwrap().window;
        assert_eq!((w.len(), w[0].percent.as_str()), (1, "a.used"));
        for (bad, why) in [
            (quota(4, true, QUOTA), "min_engine below 5"),
            (quota(5, false, QUOTA), "no usage file"),
            (quota(5, true, ""), "no window"),
            (quota(5, true, &QUOTA.replace("a.used", "")), "empty path"),
            (
                quota(5, true, &QUOTA.replace("a.used", "a..b")),
                "empty key",
            ),
            (
                quota(5, true, &QUOTA.replace("a.used", &"k".repeat(129))),
                "long path",
            ),
            (
                quota(5, true, &format!("{QUOTA}extra = 1\n")),
                "unknown key",
            ),
            (
                quota(5, true, &QUOTA.replace("resets = \"a.at\"\n", "")),
                "missing resets",
            ),
            (quota(5, true, &QUOTA.repeat(5)), "too many windows"),
            (
                quota(5, true, &format!("at = \"\"\n{QUOTA}")),
                "empty at path",
            ),
        ] {
            assert!(Manifest::parse(&bad).is_err(), "{why}");
        }
        assert!(Manifest::parse(&quota(5, true, &QUOTA.repeat(4))).is_ok());
        let with_at =
            Manifest::parse(&quota(5, true, &format!("at = \"timestamp\"\n{QUOTA}"))).unwrap();
        assert_eq!(with_at.quota.unwrap().at.as_deref(), Some("timestamp"));
    }

    /// ADR-0091 Amendment A: `[quota.command]` needs `min_engine` 35, the kind's own program, a select path whose `[]` marks only end a
    /// key, exactly one of each pair of paths and no file mapping beside it; no usage file is needed.
    #[test]
    fn a_quota_command_is_validated() {
        const CMD: &str = "[quota.command]\nargv = [\"k\", \"usage\", \"--json\"]\nselect = \"command.data.groups[].buckets[]\"\n\
                           remaining_fraction = \"remaining_fraction\"\nwindow = \"window\"\nresets = \"reset_time\"\n";
        let m = Manifest::parse(&quota(35, false, CMD)).unwrap();
        let c = m.quota.unwrap().command.unwrap();
        assert_eq!(c.argv, ["k", "usage", "--json"]);
        assert_eq!(c.select, "command.data.groups[].buckets[]");
        for (bad, why) in [
            (quota(34, false, CMD), "min_engine below 35"),
            (
                quota(35, false, &CMD.replace("[\"k\",", "[\"sh\",")),
                "another program",
            ),
            (
                quota(
                    35,
                    false,
                    &CMD.replace("argv = [\"k\", \"usage\", \"--json\"]", "argv = []"),
                ),
                "no program",
            ),
            (
                quota(35, false, &CMD.replace("\"--json\"", "\"\"")),
                "an empty argument",
            ),
            (
                quota(35, false, &CMD.replace("groups[]", "gr[o]ups")),
                "a bracket inside a key",
            ),
            (
                quota(35, false, &CMD.replace("groups[]", "[]")),
                "an empty key",
            ),
            (
                quota(35, false, &format!("{CMD}percent = \"p\"\n")),
                "both percent and remaining_fraction",
            ),
            (
                quota(35, false, &CMD.replace("window = \"window\"\n", "")),
                "neither minutes nor window",
            ),
            (
                quota(35, false, &format!("{QUOTA}{CMD}")),
                "a file mapping beside it",
            ),
            (
                quota(35, false, &format!("at = \"t\"\n{CMD}")),
                "a line time",
            ),
            (
                quota(35, false, &format!("{CMD}shell = true\n")),
                "an unknown key",
            ),
        ] {
            assert!(Manifest::parse(&bad).is_err(), "{why}");
        }
    }

    /// ADR-0156 note 9 (t-10725): `[login_identity]` names a JSON file below the person's home and a dotted key; anything that could
    /// leave the home, or an empty part, is refused.
    #[test]
    fn a_login_identity_is_validated() {
        let with = |tail: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\n[login_identity]\n{tail}"
            ))
        };
        let m = with("file = \"{home}/.k/auth.json\"\nkey = \"tokens.account_id\"\n").unwrap();
        let l = m.login_identity.unwrap();
        assert_eq!(
            (l.file.as_str(), l.key.as_str()),
            ("{home}/.k/auth.json", "tokens.account_id")
        );
        for (tail, why) in [
            (
                "file = \"/etc/k.json\"\nkey = \"a\"\n",
                "not below the home",
            ),
            (
                "file = \"{home}/../k.json\"\nkey = \"a\"\n",
                "leaves the home",
            ),
            ("file = \"{home}/a//k.json\"\nkey = \"a\"\n", "empty part"),
            ("file = \"{home}/\"\nkey = \"a\"\n", "no file"),
            ("file = \"{home}/k.json\"\nkey = \"\"\n", "empty key"),
            (
                "file = \"{home}/k.json\"\nkey = \"a..b\"\n",
                "empty key part",
            ),
            (
                "file = \"{home}/k.json\"\nkey = \"a\"\nextra = 1\n",
                "unknown key",
            ),
        ] {
            assert!(with(tail).is_err(), "{why}");
        }
    }

    /// ADR-0091 Amendment B: the kind's own program is `[process] launch[0]`, else `[structured] acp.argv[0]`, else `[adapter] command[0]`,
    /// and a `[quota.command]` may run only that one.
    #[test]
    fn a_quota_command_runs_the_program_a_structured_or_adapter_kind_starts() {
        const CMD: &str = "[quota.command]\nargv = [\"agy\", \"usage\", \"--json\"]\nselect = \"w[]\"\nremaining_fraction = \"f\"\nwindow = \"n\"\nresets = \"r\"\n";
        let head = "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 35\n";
        let acp = format!("{head}[structured]\nacp = {{ argv = [\"agy\", \"acp\"] }}\n{CMD}");
        let m = Manifest::parse(&acp).expect("an ACP kind's own program");
        assert_eq!(m.own_program(), Some("agy"));
        assert!(m.quota.unwrap().command.is_some());
        let adapter = format!("{head}[adapter]\ncommand = [\"agy\", \"--adapter\"]\n{CMD}");
        assert!(
            Manifest::parse(&adapter).is_ok(),
            "an adapter kind's own program"
        );
        for (bad, why) in [
            (
                acp.replace("[\"agy\", \"usage\"", "[\"sh\", \"usage\""),
                "another program than the ACP one",
            ),
            (
                adapter.replace("[\"agy\", \"usage\"", "[\"sh\", \"usage\""),
                "another program than the adapter's",
            ),
            (
                acp.replace("min_engine = 35", "min_engine = 34"),
                "an engine below 35",
            ),
        ] {
            assert!(Manifest::parse(&bad).is_err(), "{why}");
        }
        // A terminal kind keeps its launch program first, even when it also names an ACP one.
        let both = format!(
            "{head}[process]\nlaunch = [\"k\"]\n[structured]\nacp = {{ argv = [\"agy\", \"acp\"] }}\n{CMD}"
        );
        assert!(
            Manifest::parse(&both).is_err(),
            "launch wins over the ACP program"
        );
    }

    /// ADR-0154: `[sessions]` reads a folder under the home (or the tool's own, which an account's replaces), names plain paths, needs
    /// a resume command with the session id, and a title needs `[reply]`.
    #[test]
    fn sessions_need_a_home_glob_plain_paths_and_a_resume() {
        let base = "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\n";
        let resume = "[resume]\nargv = [\"k\", \"--resume\", \"{session_id}\"]\n";
        let good = "[sessions]\nglob = \"{config_dir}/p/*/*.jsonl\"\nconfig_dir = \"{home}/.k\"\nid = \"sessionId\"\ncwd = \"cwd\"\n";
        let m = Manifest::parse(&format!("{base}{resume}{good}")).expect("valid sessions");
        let sp = m.sessions.expect("sessions");
        assert!(!sp.title && !sp.launch_args && sp.id_after.is_none());
        assert_eq!(
            sp.expanded_glob("/h", None).as_deref(),
            Some("/h/.k/p/*/*.jsonl")
        );
        let with_after =
            Manifest::parse(&format!("{base}{resume}{good}id_after = \"/\"\n")).expect("id_after");
        assert_eq!(
            with_after.sessions.expect("sessions").id_after.as_deref(),
            Some("/")
        );
        for bad in [
            // No resume command: nothing to start a picked session with.
            format!("{base}{good}"),
            format!("{base}{resume}{}", good.replace("{config_dir}/", "/etc/")),
            format!(
                "{base}{resume}{}",
                good.replace("config_dir = \"{home}/.k\"\n", "")
            ),
            format!("{base}{resume}{}", good.replace("{home}/.k", "/tmp/.k")),
            format!("{base}{resume}{}", good.replace("/p/", "/../")),
            format!("{base}{resume}{}", good.replace("sessionId", "a b")),
            format!("{base}{resume}{}", good.replace("\"cwd\"", "\"a..b\"")),
            // A title needs the kind's `[reply]` rules.
            format!("{base}{resume}{good}title = true\n"),
            format!("{base}{resume}{good}title_skip = [\"\"]\n"),
            format!("{base}{resume}{good}id_after = \"\"\n"),
            format!("{base}{resume}{good}id_after = \"123456789\"\n"),
        ] {
            assert!(
                matches!(Manifest::parse(&bad), Err(ManifestError::Invalid { field }) if field == "sessions"),
                "{bad}"
            );
        }
    }

    /// ADR-0154 Amendment A (engine 54): `format = "document"` for a chat kind the node's bridge runs, without `[resume] argv`, its keys
    /// top-level names; the bridge is then started `--strict-resume`. Not for a terminal kind, an adapter of its own, an older engine,
    /// nor with the line format's own fields.
    #[test]
    fn document_sessions_are_a_bridge_chat_kinds_and_make_its_bridge_strict() {
        let head = |engine: u32| {
            format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n")
        };
        let chat = "[structured]\nacp = { argv = [\"k\", \"acp\"] }\n";
        let good = "[sessions]\nformat = \"document\"\nglob = \"{config_dir}/p/*/s/sess_*.json\"\nconfig_dir = \"{home}/.k\"\nid = \"id\"\ncwd = \"cwd\"\ntime = \"createdAt\"\ntitle_at = \"title\"\n";
        let m = Manifest::parse(&format!("{}{chat}{good}", head(54))).expect("document sessions");
        let sp = m.sessions.as_ref().expect("sessions");
        assert!(sp.document());
        assert_eq!(sp.title_at, "title");
        let driver = m.driver(std::path::Path::new("agora")).expect("bridge");
        assert_eq!(
            driver.command[..4],
            ["agora", "acp-bridge", crate::acp::STRICT_RESUME_FLAG, "--"]
        );
        // A chat kind without them keeps the plain bridge.
        let plain = Manifest::parse(&format!("{}{chat}", head(54))).expect("chat kind");
        assert_eq!(
            plain
                .driver(std::path::Path::new("agora"))
                .expect("bridge")
                .command[..3],
            ["agora", "acp-bridge", "--"]
        );
        let terminal = "[process]\nlaunch = [\"k\"]\n[resume]\nargv = [\"k\", \"--resume\", \"{session_id}\"]\n";
        for bad in [
            format!("{}{chat}{good}", head(53)),
            format!("{}{terminal}{good}", head(54)),
            format!("{}{terminal}{chat}{good}", head(54)),
            format!("{}[adapter]\ncommand = [\"k\"]\n{good}", head(54)),
            format!(
                "{}{chat}{}",
                head(54),
                good.replace("sess_*.json", "sess_*.jsonl")
            ),
            format!(
                "{}{chat}{}",
                head(54),
                good.replace("\"document\"", "\"lines\"")
            ),
            format!("{}{chat}{}", head(54), good.replace("\"cwd\"", "\"a.cwd\"")),
            format!("{}{chat}{}", head(54), good.replace("\"title\"", "\"a b\"")),
            format!("{}{chat}{good}title = true\n", head(54)),
            format!("{}{chat}{good}launch_args = true\n", head(54)),
            format!("{}{chat}{good}id_after = \"/\"\n", head(54)),
            format!(
                "{}{chat}{good}select = {{ path = \"type\", equals = \"s\" }}\n",
                head(54)
            ),
            // `title_at` belongs to the document format only.
            format!(
                "{}{terminal}{}",
                head(54),
                good.replace("format = \"document\"\n", "")
                    .replace("sess_*.json", "*.jsonl")
            ),
        ] {
            assert!(
                matches!(Manifest::parse(&bad), Err(ManifestError::Invalid { field }) if field == "sessions"),
                "{bad}"
            );
        }
    }

    /// ADR-0134 (t-6641, engine 43): a `[usage.file]` or `[session.file]` glob may start at `{config_dir}`, the run's account folder or
    /// the kind's own (`[sessions] config_dir`); never before engine 43, never without that default, and never anywhere but the start.
    #[test]
    fn a_file_glob_may_start_at_the_run_s_config_folder_from_engine_43() {
        let at = |engine: u32, body: &str| {
            Manifest::parse(&format!(
                "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n\
                 [resume]\nargv = [\"k\", \"--resume\", \"{{session_id}}\"]\n{body}"
            ))
        };
        let sessions = "[sessions]\nglob = \"{config_dir}/p/*/*.jsonl\"\nconfig_dir = \"{home}/.k\"\nid = \"sessionId\"\ncwd = \"cwd\"\n";
        let usage = "[usage]\nsource = \"file\"\n[usage.file]\nglob = \"{config_dir}/p/*/*.jsonl\"\ncwd = \"cwd\"\nmodel = \"m\"\ninput = \"i\"\noutput = \"o\"\nmode = \"delta\"\n";
        let session = "[session.file]\nglob = \"{config_dir}/s/*.jsonl\"\nid = \"payload.id\"\ncwd = \"payload.cwd\"\n";
        let m = at(43, &format!("{sessions}{usage}{session}"))
            .expect("engine 43 with a default folder");
        let glob = m
            .usage
            .as_ref()
            .unwrap()
            .file
            .as_ref()
            .unwrap()
            .glob
            .clone();
        assert_eq!(m.run_glob(&glob, None), "{home}/.k/p/*/*.jsonl");
        assert_eq!(
            m.run_glob(&glob, Some("/agora/accounts/a1/home/")),
            "/agora/accounts/a1/home/p/*/*.jsonl"
        );
        assert_eq!(
            m.run_glob("{home}/.k/x/*.jsonl", Some("/acct")),
            "{home}/.k/x/*.jsonl"
        );
        let file = m
            .session
            .as_ref()
            .unwrap()
            .file
            .as_ref()
            .unwrap()
            .glob
            .clone();
        assert_eq!(m.run_glob(&file, Some("/acct")), "/acct/s/*.jsonl");
        for (engine, body, field) in [
            (42, format!("{sessions}{usage}"), "usage.file"),
            (42, format!("{sessions}{session}"), "session"),
            (43, usage.to_string(), "usage.file"),
            (43, session.to_string(), "session"),
            (
                43,
                format!(
                    "{sessions}{}",
                    usage.replace("{config_dir}/p", "{home}/x/{config_dir}/p")
                ),
                "usage.file",
            ),
            (
                43,
                format!(
                    "{sessions}{}",
                    usage.replace("{config_dir}/p", "{config_dir}/../p")
                ),
                "usage.file",
            ),
        ] {
            assert!(
                matches!(at(engine, &body), Err(ManifestError::Invalid { field: f }) if f == field),
                "{engine} {body}"
            );
        }
    }

    #[test]
    fn a_usage_file_needs_a_home_glob_real_paths_and_a_known_format() {
        let m = Manifest::parse(&with(GOOD)).unwrap();
        assert_eq!(m.usage.unwrap().file.unwrap().mode, UsageMode::Delta);
        for bad in [
            GOOD.replace("{home}/", "/etc/"),
            GOOD.replace("{home}/.k", "{home}/../x"),
            GOOD.replace("cwd = \"cwd\"", "cwd = \"\""),
            format!("{GOOD}format = \"csv\"\n"),
            format!("{GOOD}extra = 1\n"),
            GOOD.replace("mode = \"delta\"", "mode = \"sometimes\""),
        ] {
            assert!(Manifest::parse(&with(&bad)).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod session_tests {
    use super::*;

    const BASE: &str = "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\n";
    const FILE: &str =
        "[session.file]\nglob = \"{home}/.x/*.jsonl\"\nid = \"payload.id\"\ncwd = \"payload.cwd\"\n";

    /// G005 (t-570): how much a manifest's screen rules may cost is bounded, since the node compiles every regex when it loads the
    /// manifest and keeps a detector for each agent of the kind: at most 64 rules in a list, 16 conditions in a rule, 32 regexes in the
    /// manifest (rules, conditions, anchors and the input box together), each compiling within 256 KiB. Before, a 20 KiB manifest of 200
    /// `\w{20}` rules cost 336 MiB per detector (.temp_files/adprobe prove_G005). The shipped manifests use at most 7, 8, 5 and 10.7 KB.
    #[test]
    fn a_manifests_rules_and_regexes_are_bounded() {
        let rule = |i: usize, body: &str| {
            format!("[[rules]]\nid = \"r{i}\"\nstate = \"working\"\npriority = 1\nregion = \"bottom_lines(5)\"\n{body}\n")
        };
        let with = |rules: &str| {
            format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\n{rules}")
        };
        let refused = |src: &str, at: &str| matches!(Manifest::parse(src), Err(ManifestError::Invalid { field }) if field == at);
        let plain = |n: usize| {
            (0..n)
                .map(|i| rule(i, &format!("contains = \"t{i}\"")))
                .collect::<String>()
        };
        assert!(Manifest::parse(&with(&plain(64))).is_ok());
        assert!(refused(&with(&plain(65)), "rules"));
        let conditions = |n: usize| {
            let list: Vec<String> = (0..n)
                .map(|i| format!("{{ contains = \"c{i}\" }}"))
                .collect();
            rule(0, &format!("all = [{}]", list.join(", ")))
        };
        assert!(Manifest::parse(&with(&conditions(16))).is_ok());
        assert!(refused(&with(&conditions(17)), "rules[0].conditions"));
        let regexes = |n: usize| {
            (0..n)
                .map(|i| rule(i, &format!("regex = 'x{i}'")))
                .collect::<String>()
        };
        assert!(Manifest::parse(&with(&regexes(32))).is_ok());
        assert!(refused(&with(&regexes(33)), "regexes"));
        // Counted over every list and condition: 16 rules of two regexes each are 32, one more condition is 33.
        let pairs = |n: usize, extra: bool| {
            (0..n)
                .map(|i| {
                    let more = if extra && i == 0 {
                        ", { regex = 'z' }"
                    } else {
                        ""
                    };
                    rule(
                        i,
                        &format!("regex = 'x{i}'\nall = [{{ regex = 'y{i}' }}{more}]"),
                    )
                })
                .collect::<String>()
        };
        assert!(Manifest::parse(&with(&pairs(16, false))).is_ok());
        assert!(refused(&with(&pairs(16, true)), "regexes"));
        // A regex that compiles only past 256 KiB (`\w{20}` takes about a MiB) is refused; five Unicode `\w` load, and so does the
        // shipped input box regex (10.7 KB).
        assert!(refused(
            &with(&rule(0, r"regex = '\w{20}'")),
            "rules[0].regex"
        ));
        assert!(Manifest::parse(&with(&rule(0, r"regex = '\w+: \w+ \w+ \w+ \w+'"))).is_ok());
        assert!(crate::rules::compile(
            r"^─{20,}\n❯[^\S\n]+\S(?s:.*?)\n─{20,}\n(?:[^\n]*\n)?[^\n]*shift\+tab to cycle"
        )
        .is_ok());
    }

    #[test]
    fn a_session_spec_names_its_id_one_way_only() {
        let ok = Manifest::parse(&format!(
            "{BASE}[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n"
        ))
        .unwrap();
        assert_eq!(ok.session.unwrap().id_args[1], "{session_id}");
        assert!(Manifest::parse(&format!("{BASE}{FILE}")).is_ok());
        for bad in [
            "[session]\nid_args = [\"--session-id\"]\n".to_string(),
            "[session.file]\nglob = \"/etc/*.jsonl\"\nid = \"a\"\ncwd = \"b\"\n".to_string(),
            "[session.file]\nglob = \"{home}/../*.jsonl\"\nid = \"a\"\ncwd = \"b\"\n".to_string(),
            format!("[session]\nid_args = [\"{{session_id}}\"]\n{FILE}"),
        ] {
            assert!(Manifest::parse(&format!("{BASE}{bad}")).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod mcp_tests {
    use super::*;

    fn load(mcp: &str) -> Result<Manifest, ManifestError> {
        Manifest::parse(&format!(
            "kind = \"x\"\ndisplay_name = \"X\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"x\"]\n[mcp]\n{mcp}"
        ))
    }

    #[test]
    fn a_config_file_needs_a_non_empty_path() {
        assert!(load("method = \"config_file\"\npath = \".mcp.json\"\n").is_ok());
        // A present-but-empty path is present but unusable: `inject` would resolve it to the worktree
        // itself and the start would fail late writing a directory. Refused at load, like every other
        // unusable field, so `agora doctor` can name it.
        let e = load("method = \"config_file\"\npath = \"\"\n").unwrap_err();
        assert_eq!(
            e,
            ManifestError::Invalid {
                field: "mcp".into()
            },
            "{e}"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod host_tests {
    use super::*;

    fn with(engine: u32, host: &str) -> String {
        format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n[process]\nlaunch = [\"k\"]\n[host]\n{host}")
    }

    const GOOD: &str = "args = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\nversion_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n";

    #[test]
    fn features_path_is_optional_bounded_and_versioned() {
        let parse = |engine, path: &str| {
            Manifest::parse(&with(engine, &format!("{GOOD}features_path = {path:?}")))
        };
        let path = "hostProtocol.features";
        assert!(parse(45, path).is_err());
        assert_eq!(
            parse(46, path)
                .unwrap()
                .host
                .unwrap()
                .features_path
                .as_deref(),
            Some(path)
        );
        assert!(parse(46, &"a".repeat(128)).is_ok());
        for bad in ["", "a..b", "features[0]", &"a".repeat(129)] {
            assert!(parse(46, bad).is_err());
        }
    }

    /// ADR-0190 slice 1: the section parses at engine 42 and is refused below it (an older engine would ignore it); an unknown key, a
    /// shell word in `probe` or `args`, a bad path and `min = 0` are refused; a kind without it has none.
    #[test]
    fn the_host_section_is_read_and_checked() {
        let h = Manifest::parse(&with(42, GOOD)).unwrap().host.unwrap();
        assert_eq!(h.args, ["--from-agora"]);
        assert_eq!(h.probe, ["--version", "--json"]);
        assert_eq!(
            (h.version_path.as_str(), h.versions_path.as_str(), h.min),
            ("hostProtocol.version", "hostProtocol.agoraVersions", 1)
        );
        assert!(Manifest::parse(&with(42, "").replace("[host]\n", ""))
            .unwrap()
            .host
            .is_none());
        let refused = |text: &str| matches!(Manifest::parse(text), Err(ManifestError::Invalid { field }) if field == "host");
        assert!(refused(&with(41, GOOD)));
        for (from, to) in [
            ("min = 1", "min = 0"),
            ("\"--json\"", "\"--json;rm\""),
            ("\"--json\"", "\"$(x)\""),
            ("\"--json\"", "\"--json x\""),
            ("\"--json\"", "\"--json=1\""),
            ("\"--json\"", "\"\""),
            ("[\"--version\", \"--json\"]", "[]"),
            ("[\"--from-agora\"]", "[\"--from-agora\", \"&\"]"),
            (
                "[\"--from-agora\"]",
                "[\"-a\", \"-b\", \"-c\", \"-d\", \"-e\"]",
            ),
            // A subcommand or a value word is not an option: never run.
            ("[\"--version\", \"--json\"]", "[\"update\"]"),
            ("[\"--version\", \"--json\"]", "[\"--version\", \"json\"]"),
            ("[\"--version\", \"--json\"]", "[\"login\", \"--json\"]"),
            ("[\"--from-agora\"]", "[\"serve\"]"),
            ("\"--json\"", "\"-\""),
            ("\"hostProtocol.version\"", "\"hostProtocol..version\""),
            ("\"hostProtocol.version\"", "\"hostProtocol.version[0]\""),
            ("\"hostProtocol.agoraVersions\"", "\"\""),
        ] {
            let text = with(42, &GOOD.replace(from, to));
            assert!(refused(&text), "{to}");
        }
        assert!(Manifest::parse(&with(42, &format!("{GOOD}lazy = true\n"))).is_err());
        let long = format!("\"{}\"", "a".repeat(MAX_HOST_ARG + 1));
        assert!(refused(&with(42, &GOOD.replace("\"--json\"", &long))));
    }

    /// ADR-0190 Amendment C (t-12314): `answers` is an optional bool, read only from engine 51 (an older engine would ignore it and
    /// never speak version 3, but a manifest that names it says it needs the engine that does); absent, it is off.
    #[test]
    fn answers_is_an_optional_bool_from_engine_51() {
        let parse = |engine, extra: &str| Manifest::parse(&with(engine, &format!("{GOOD}{extra}")));
        let refused = |r: Result<Manifest, ManifestError>| matches!(r, Err(ManifestError::Invalid { field }) if field == "host");
        assert!(refused(parse(50, "answers = true\n")));
        assert!(refused(parse(50, "answers = false\n")));
        let on = parse(51, "answers = true\n").unwrap().host.unwrap();
        assert_eq!(on.answers, Some(true));
        assert!(on.answers());
        let off = parse(51, "answers = false\n").unwrap().host.unwrap();
        assert!(!off.answers());
        let absent = parse(42, "").unwrap().host.unwrap();
        assert_eq!(absent.answers, None);
        assert!(!absent.answers());
        assert!(parse(51, "answers = \"yes\"\n").is_err());
        assert!(parse(51, "answers = 1\n").is_err());
    }

    /// ADR-0190 Amendment C build order step 5: version 3 is turned on in a shipped manifest only after a joint run with WrongStack
    /// 1.8.19 and the maintainer's word for a real agent. Until then no shipped manifest sets `answers` (step 2 is dormant).
    #[test]
    fn no_shipped_manifest_turns_answers_on_yet() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents");
        let mut hosts = 0;
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|x| x != "toml") {
                continue;
            }
            let m = Manifest::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            if let Some(h) = &m.host {
                hosts += 1;
                assert_eq!(h.answers, None, "{}", path.display());
            }
        }
        assert!(hosts > 0, "the WrongStack manifest has `[host]`");
    }

    /// ADR-0190 decision 7: the node's mesh server never starts lazily; `[mcp]` cannot name `lazy`.
    #[test]
    fn an_mcp_section_cannot_ask_for_a_lazy_mesh_server() {
        let text = |extra: &str| {
            format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"k\"]\n[mcp]\nmethod = \"config_file\"\npath = \".mcp.json\"\nformat = \"json\"\n{extra}")
        };
        assert!(Manifest::parse(&text("")).is_ok());
        assert!(Manifest::parse(&text("lazy = false\n")).is_err());
        assert!(Manifest::parse(&text("lazy = true\n")).is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod continue_tests {
    use super::*;

    fn with(resume: &str) -> String {
        format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"k\"]\n[resume]\n{resume}")
    }

    const ARGV: &str = "argv = [\"k\", \"--resume\", \"{session_id}\"]\n";

    fn good() -> String {
        with(&format!("{ARGV}continue_argv = [\"k\", \"--resume\", \"{{session_id}}\", \"{{continue}}\"]\ncontinue = \"Check the state of what you were doing, then carry on.\"\n"))
    }

    /// `[resume] fresh_argv` starts the session from nothing: it needs a program and `{session_id}`, and takes no message.
    #[test]
    fn a_fresh_start_command_is_read_and_checked() {
        let ok = format!("{ARGV}fresh_argv = [\"k\", \"--session-id\", \"{{session_id}}\"]\n");
        let r = Manifest::parse(&with(&ok)).unwrap().resume.unwrap();
        assert_eq!(r.fresh_argv, ["k", "--session-id", "{session_id}"]);
        assert!(Manifest::parse(&with(ARGV))
            .unwrap()
            .resume
            .unwrap()
            .fresh_argv
            .is_empty());
        for bad in [
            "fresh_argv = [\"k\", \"--session-id\"]",
            "fresh_argv = [\"\", \"{session_id}\"]",
            "fresh_argv = [\"{session_id}\"]",
            "fresh_argv = [\"{x}k\", \"{session_id}\"]",
            "fresh_argv = [\"k\", \"{session_id}\", \"{continue}\"]",
        ] {
            assert!(
                Manifest::parse(&with(&format!("{ARGV}{bad}\n"))).is_err(),
                "{bad}"
            );
        }
    }

    /// ADR-0118 Amendment D: `fork_args` carries `{new_session_id}` exactly once and nothing else to fill in, needs engine 41, and the
    /// placeholder is refused in the other resume commands; a manifest without it is resumed as before.
    #[test]
    fn fork_arguments_are_read_and_checked() {
        let at = |engine: u32, rest: &str| {
            with(rest).replace("min_engine = 2", &format!("min_engine = {engine}"))
        };
        let ok = format!(
            "{ARGV}fork_args = [\"--fork-session\", \"--session-id\", \"{{new_session_id}}\"]\n"
        );
        let r = Manifest::parse(&at(41, &ok)).unwrap().resume.unwrap();
        assert_eq!(
            r.fork_args,
            ["--fork-session", "--session-id", NEW_SESSION_ID]
        );
        assert!(Manifest::parse(&with(ARGV))
            .unwrap()
            .resume
            .unwrap()
            .fork_args
            .is_empty());
        // An older engine level does not know the key.
        assert!(Manifest::parse(&at(40, &ok)).is_err());
        let refused = |rest: &str| match Manifest::parse(&at(41, rest)) {
            Err(ManifestError::Invalid { field }) => field == "resume.fork_args",
            _ => false,
        };
        for bad in [
            "fork_args = [\"--fork-session\"]",
            "fork_args = [\"--session-id\", \"{new_session_id}\", \"{new_session_id}\"]",
            "fork_args = [\"--session-id={new_session_id}{new_session_id}\"]",
            "fork_args = [\"--session-id\", \"{new_session_id}\", \"{session_id}\"]",
            "fork_args = [\"--session-id\", \"{new_session_id}\", \"{continue}\"]",
            "fork_args = [\"--session-id\", \"{new_session_id}\", \"{other}\"]",
            "fork_args = [\"\", \"{new_session_id}\"]",
            "fork_args = [\"--x\\u0000\", \"{new_session_id}\"]",
        ] {
            assert!(refused(&format!("{ARGV}{bad}\n")), "{bad}");
        }
        // The placeholder anywhere but `fork_args` would reach the tool as written.
        assert!(refused(
            "argv = [\"k\", \"--resume\", \"{session_id}\", \"{new_session_id}\"]\n"
        ));
        assert!(refused(&format!(
            "{ARGV}fresh_argv = [\"k\", \"--session-id\", \"{{session_id}}\", \"{{new_session_id}}\"]\n"
        )));
        assert!(refused(&format!(
            "{ARGV}continue_argv = [\"k\", \"{{session_id}}\", \"{{new_session_id}}\", \"{{continue}}\"]\ncontinue = \"carry on\"\n"
        )));
        // Nor in the "carry on" sentence, which is data and holds no placeholder at all.
        assert!(matches!(
            Manifest::parse(&at(
                41,
                &format!(
                    "{ARGV}continue_argv = [\"k\", \"{{session_id}}\", \"{{continue}}\"]\ncontinue = \"go {{new_session_id}}\"\n"
                )
            )),
            Err(ManifestError::Invalid { field }) if field == "resume.continue"
        ));
        // `--session-id={new_session_id}`: one argument with the id inside it is fine.
        assert!(Manifest::parse(&at(
            41,
            &format!(
                "{ARGV}fork_args = [\"--fork-session\", \"--session-id={{new_session_id}}\"]\n"
            )
        ))
        .is_ok());
    }

    /// ADR-0060 Amendment A: the two fields go together and the sentence is data that cannot act as an option, a placeholder or a second
    /// line; a manifest without them is resumed as before.
    #[test]
    fn a_carry_on_sentence_is_read_and_checked() {
        let m = Manifest::parse(&good()).unwrap();
        let r = m.resume.unwrap();
        assert_eq!(r.continue_argv.last().unwrap(), "{continue}");
        assert!(r.continue_text.unwrap().starts_with("Check the state"));
        // None of it: fine.
        assert!(Manifest::parse(&with(ARGV))
            .unwrap()
            .resume
            .unwrap()
            .continue_argv
            .is_empty());
        let bad = |resume: &str| Manifest::parse(&with(resume)).is_err();
        let argv = "continue_argv = [\"k\", \"--resume\", \"{session_id}\", \"{continue}\"]\n";
        // One without the other.
        assert!(bad(&format!("{ARGV}{argv}")));
        assert!(bad(&format!("{ARGV}continue = \"Carry on.\"\n")));
        // The sentence: an option, a placeholder, a second line, empty, too long.
        for text in [
            "--yolo",
            "Carry {session_id}",
            "Carry on\\nand rm",
            "  ",
            &"x".repeat(MAX_CONTINUE_BYTES + 1),
        ] {
            assert!(
                bad(&format!("{ARGV}{argv}continue = \"{text}\"\n")),
                "{text:?}"
            );
        }
        // The command: no session id, no {continue}, {continue} twice, {continue} glued to another word.
        let t = "continue = \"Carry on.\"\n";
        assert!(bad(&format!(
            "{ARGV}continue_argv = [\"k\", \"{{continue}}\"]\n{t}"
        )));
        assert!(bad(&format!(
            "{ARGV}continue_argv = [\"k\", \"{{session_id}}\"]\n{t}"
        )));
        assert!(bad(&format!("{ARGV}continue_argv = [\"k\", \"{{session_id}}\", \"{{continue}}\", \"{{continue}}\"]\n{t}")));
        assert!(bad(&format!(
            "{ARGV}continue_argv = [\"k\", \"{{session_id}}\", \"say {{continue}}\"]\n{t}"
        )));
        assert!(bad(&format!(
            "{ARGV}continue_argv = [\"\", \"{{session_id}}\", \"{{continue}}\"]\n{t}"
        )));
    }

    /// Item 4: a chat kind may give the sentence alone. No other kind may, nor an engine that would not know it.
    #[test]
    fn only_a_chat_kind_gives_the_sentence_alone() {
        let kind = |engine: u32, body: &str, resume: &str| {
            Manifest::parse(&format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {engine}\n{body}[resume]\n{resume}"))
        };
        let chat = "[structured]\nacp = { argv = [\"k\", \"acp\"] }\n";
        let says = "continue = \"Carry on.\"\n";
        let r = kind(53, chat, says).unwrap().resume.unwrap();
        assert_eq!(r.continue_text.as_deref(), Some("Carry on."));
        assert!(r.argv.is_empty() && r.continue_argv.is_empty());
        let refused = |engine, body: &str, resume: &str, wrong: &str| {
            let got = kind(engine, body, resume);
            assert!(
                matches!(&got, Err(ManifestError::Invalid { field }) if field == wrong),
                "{body}{resume}: {got:?}"
            );
        };
        refused(52, chat, says, "resume.argv");
        let terminal = "[process]\nlaunch = [\"k\"]\n";
        refused(53, terminal, says, "resume.argv");
        refused(53, &format!("{terminal}{chat}"), says, "resume.argv");
        refused(53, "[adapter]\ncommand = [\"k\"]\n", says, "resume.argv");
        // Nothing, a sentence that is none, and a command beside it.
        refused(53, chat, "", "resume.continue");
        refused(53, chat, "continue = \"--yolo\"\n", "resume.continue");
        let both = format!("{says}continue_argv = [\"k\", \"{{session_id}}\", \"{{continue}}\"]\n");
        refused(53, chat, &both, "resume.argv");
        let fork = format!("{says}fork_args = [\"{{new_session_id}}\"]\n");
        refused(53, chat, &fork, "resume.argv");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod hooks_tests {
    use super::*;

    const BASE: &str = "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"k\"]\n";
    const HOOKS: &str = "[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\nsession = \"session_id\"\n\
        [[hooks.event]]\nname = \"UserPromptSubmit\"\nstate = \"working\"\n\
        [[hooks.event]]\nname = \"Notification\"\nmatcher = \"permission_prompt\"\nstate = \"blocked\"\n";
    const STOP: &str = "[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n";

    fn parse(tail: &str) -> Result<Manifest, ManifestError> {
        Manifest::parse(&format!("{BASE}{tail}"))
    }

    /// ADR-0161 Amendment B: `tool`, `call` and the events around a call go together, from engine 55.
    #[test]
    fn a_tool_calls_words_and_events_go_together() {
        let at = |engine: u32, paths: &str, before: &str, after: &str| {
            Manifest::parse(&format!(
                "{}[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n{paths}\
                 [[hooks.event]]\nname = \"PreToolUse\"\nstate = \"working\"\n{before}\
                 [[hooks.event]]\nname = \"PostToolUse\"\nstate = \"working\"\n{after}\
                 [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n",
                BASE.replace("min_engine = 1", &format!("min_engine = {engine}"))
            ))
        };
        let (tool, both) = (
            "tool = \"tool_name\"\n",
            "tool = \"tool_name\"\ncall = \"tool_use_id\"\n",
        );
        let (start, end) = ("call = \"start\"\n", "call = \"end\"\n");
        for paths in [tool, both] {
            let h = at(55, paths, start, end).unwrap().hooks.unwrap();
            assert_eq!(h.call_of("PreToolUse"), Some(HookCall::Start));
            assert_eq!(h.call_of("PostToolUse"), Some(HookCall::End));
            assert_eq!((h.call_of("Stop"), h.call_of("Other")), (None, None));
        }
        assert!(at(54, "", "", "").is_ok());
        for (engine, paths, before, after, why) in [
            (54, both, start, end, "engine 55"),
            (55, "call = \"id\"\n", start, end, "an id without a name"),
            (55, "tool = \"a b\"\n", start, end, "no plain path"),
            (55, "", start, end, "events without a name"),
            (55, tool, "", "", "a name without events"),
            (55, tool, start, "", "no end"),
            (55, tool, "", end, "no start"),
            (55, tool, start, "call = \"over\"\n", "an unknown part"),
        ] {
            assert!(at(engine, paths, before, after).is_err(), "{why}");
        }
        // The names whose end is said: all without the key, else those alone.
        assert!(at(55, both, start, end)
            .unwrap()
            .hooks
            .unwrap()
            .says_end_of("X"));
        let named = |names: &str| at(55, &format!("{both}ended_tools = {names}\n"), start, end);
        let h = named(r#"["Bash", "mcp__a__b"]"#).unwrap().hooks.unwrap();
        for (tool, says) in [
            ("Bash", true),
            ("mcp__a__b", true),
            ("mcp__a", false),
            ("bash", false),
            ("", false),
        ] {
            assert_eq!(h.says_end_of(tool), says, "{tool}");
        }
        for bad in [r#"[]"#, r#"[""]"#, r#"["a\nb"]"#] {
            assert!(named(bad).is_err(), "{bad}");
        }
        assert!(at(55, "ended_tools = [\"Bash\"]\n", "", "").is_err());
    }

    #[test]
    fn hooks_are_read_and_bounded() {
        let h = parse(HOOKS).unwrap().hooks.unwrap();
        assert_eq!(
            (h.trust_ms, h.event.len(), h.event[1].state),
            (5000, 2, HookState::Blocked)
        );
        assert!(parse("").unwrap().hooks.is_none());
        for bad in [
            HOOKS.replace("claude_settings_json", "yaml"),
            HOOKS.replace("\"{hooks_file}\"", "\"x.json\""),
            HOOKS.replace("state = \"working\"", "state = \"unknown\""),
            HOOKS.replace(
                "session = \"session_id\"\n",
                "session = \"session_id\"\ntrust_ms = 999\n",
            ),
            HOOKS.replace("[hooks]\n", "[hooks]\ninstall = \"builtin:example\"\n"),
            HOOKS.replace("UserPromptSubmit", &"x".repeat(65)),
            HOOKS.replace("permission_prompt", "a\u{7}b"),
            HOOKS.replace("UserPromptSubmit", "X & calc"),
            HOOKS.replace("UserPromptSubmit", "$(id)"),
            HOOKS.replace("session = \"session_id\"", "session = \"a b\""),
            HOOKS.replace("session = \"session_id\"", "session = \"x;rm\""),
            format!("{HOOKS}{}", STOP.repeat(15)),
        ] {
            assert!(parse(&bad).is_err(), "{bad}");
        }
        assert!(parse(&format!("{HOOKS}{}", STOP.repeat(14))).is_ok());
        assert!(parse(&HOOKS.replace("session = \"session_id\"\n", "trust_ms = 60000\n")).is_ok());
    }

    /// t-6321: `[hooks] settings` needs engine 32 and a `claude_settings_json` file, plain names (never the file's own keys), at most 16.
    #[test]
    fn hook_settings_need_engine_32_a_settings_file_and_plain_names() {
        let with = |engine: u32, settings: &str| {
            Manifest::parse(&format!(
                "{}{}",
                BASE.replace("min_engine = 1", &format!("min_engine = {engine}")),
                HOOKS.replace(
                    "[hooks]\n",
                    &format!("[hooks]\nsettings = {{ {settings} }}\n")
                )
            ))
        };
        let m = with(32, "promptSuggestionEnabled = false").unwrap();
        assert_eq!(
            m.hooks.unwrap().settings.get("promptSuggestionEnabled"),
            Some(&false)
        );
        assert!(
            with(31, "promptSuggestionEnabled = false").is_err(),
            "engine 32"
        );
        for bad in [
            "hooks = false",
            "statusLine = true",
            "\"a b\" = true",
            "\"x_y\" = true",
            "\"$(id)\" = true",
            "x = \"yes\"",
        ] {
            assert!(with(32, bad).is_err(), "{bad}");
        }
        let many: Vec<String> = (0..17).map(|i| format!("k{i} = true")).collect();
        assert!(with(32, &many.join(", ")).is_err(), "at most 16");
        assert!(with(32, &many[..16].join(", ")).is_ok());
    }

    /// ADR-0175 decision 1 (t-6330): `mail` needs engine 33, a known word, the same word on every entry of one event name, and at most
    /// one event name that ends a turn; the node reads it by the event's name.
    #[test]
    fn hook_mail_needs_engine_33_one_word_per_event_and_one_stop() {
        let with = |engine: u32, tail: &str| {
            Manifest::parse(&format!(
                "{}{HOOKS}{tail}",
                BASE.replace("min_engine = 1", &format!("min_engine = {engine}"))
            ))
        };
        let mailed =
            "[[hooks.event]]\nname = \"PostToolUse\"\nstate = \"working\"\nmail = \"context\"\n\
                      [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nmail = \"stop\"\n";
        let h = with(33, mailed).unwrap().hooks.unwrap();
        assert_eq!(h.mail_of("PostToolUse"), Some(HookMail::Context));
        assert_eq!(h.mail_of("Stop"), Some(HookMail::Stop));
        assert_eq!(h.mail_of("UserPromptSubmit"), None);
        assert_eq!(h.mail_of("Interrupt"), None);
        assert!(with(32, mailed).is_err(), "engine 33");
        for bad in [
            mailed.replace("\"context\"", "\"body\""),
            mailed.replace("mail = \"context\"", "mail = true"),
            // Two event names that end a turn.
            mailed.replace("name = \"PostToolUse\"", "name = \"Interrupt\"").replace("\"context\"", "\"stop\""),
            // One event name, two words (the node maps the name).
            format!("{mailed}[[hooks.event]]\nname = \"Stop\"\nmatcher = \"x\"\nstate = \"idle\"\nmail = \"context\"\n"),
            format!("{mailed}[[hooks.event]]\nname = \"Stop\"\nmatcher = \"x\"\nstate = \"idle\"\n"),
        ] {
            assert!(with(33, &bad).is_err(), "{bad}");
        }
    }

    /// t-6331: `stand` needs engine 34, `stand_max_s` in 60..=1800 beside it, the format its route is written for, and an event whose
    /// mail ends a turn.
    #[test]
    fn hook_stand_needs_engine_34_its_seconds_its_format_and_a_stop() {
        let at = |engine: u32, format: &str, stand: &str, stop: bool| {
            let flag = if format == "claude_settings_json" {
                "flag = [\"--settings\", \"{hooks_file}\"]\n"
            } else {
                ""
            };
            let mail = if stop { "mail = \"stop\"\n" } else { "" };
            Manifest::parse(&format!(
                "{}[hooks]\nformat = \"{format}\"\n{flag}session = \"session_id\"\n{stand}\
                 [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n{mail}",
                BASE.replace("min_engine = 1", &format!("min_engine = {engine}"))
            ))
        };
        let claude = "stand = \"async_rewake\"\nstand_max_s = 1800\n";
        let codex = "stand = \"blocking_stop\"\nstand_max_s = 600\n";
        let h = at(34, "claude_settings_json", claude, true)
            .unwrap()
            .hooks
            .unwrap();
        assert_eq!(h.stand_route(), Some((HookStand::AsyncRewake, 1800)));
        let h = at(34, "codex_config_flags", codex, true)
            .unwrap()
            .hooks
            .unwrap();
        assert_eq!(h.stand_route(), Some((HookStand::BlockingStop, 600)));
        assert_eq!(
            at(34, "codex_config_flags", "", true)
                .unwrap()
                .hooks
                .unwrap()
                .stand_route(),
            None
        );
        assert!(
            at(33, "claude_settings_json", claude, true).is_err(),
            "engine 34"
        );
        assert!(
            at(34, "codex_config_flags", claude, true).is_err(),
            "async_rewake is a settings file's"
        );
        assert!(
            at(34, "claude_settings_json", codex, true).is_err(),
            "blocking_stop is Codex's flags'"
        );
        assert!(
            at(34, "claude_settings_json", claude, false).is_err(),
            "no event ends a turn"
        );
        for bad in [
            "stand = \"async_rewake\"\n",
            "stand_max_s = 1800\n",
            "stand = \"async_rewake\"\nstand_max_s = 59\n",
            "stand = \"async_rewake\"\nstand_max_s = 1801\n",
            "stand = \"forever\"\nstand_max_s = 1800\n",
        ] {
            assert!(at(34, "claude_settings_json", bad, true).is_err(), "{bad}");
        }
    }

    /// ADR-0200 layer 1 (t-12291): `ask` needs engine 49 and a `claude_settings_json` file (Codex's flags are refused: its dialog
    /// hides while its hook waits); one `permission` event at most, with no matcher; `ask_max_s` in 30..=600 exactly when there is one;
    /// every entry of one event name says the same.
    #[test]
    fn hook_ask_needs_engine_49_the_settings_file_one_permission_event_and_its_seconds() {
        let at = |engine: u32, format: &str, tail: &str| {
            let flag = if format == "claude_settings_json" {
                "flag = [\"--settings\", \"{hooks_file}\"]\n"
            } else {
                ""
            };
            Manifest::parse(&format!(
                "{}[hooks]\nformat = \"{format}\"\n{flag}session = \"session_id\"\n{tail}",
                BASE.replace("min_engine = 1", &format!("min_engine = {engine}"))
            ))
        };
        let permission = "[[hooks.event]]\nname = \"PermissionRequest\"\nstate = \"blocked\"\nask = \"permission\"\n";
        let ends = "[[hooks.event]]\nname = \"PostToolUse\"\nstate = \"working\"\nask = \"end\"\n\
                    [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nask = \"end\"\n";
        let good = format!("ask_max_s = 600\n{permission}{ends}");
        let h = at(49, "claude_settings_json", &good)
            .unwrap()
            .hooks
            .unwrap();
        assert_eq!(h.ask_of("PermissionRequest"), Some(HookAsk::Permission));
        assert_eq!(h.ask_of("PostToolUse"), Some(HookAsk::End));
        assert_eq!(h.ask_of("Stop"), Some(HookAsk::End));
        assert_eq!(h.ask_of("UserPromptSubmit"), None);
        let (event, secs) = h.permission_ask().unwrap();
        assert_eq!((event.name.as_str(), secs), ("PermissionRequest", 600));
        // `end` events alone need no seconds; nothing asks, so the kind has no permission ask.
        let h = at(49, "claude_settings_json", ends).unwrap().hooks.unwrap();
        assert_eq!(h.ask_of("Stop"), Some(HookAsk::End));
        assert!(h.permission_ask().is_none());
        assert!(
            at(49, "claude_settings_json", "ask_max_s = 30\n").is_err(),
            "seconds with no permission event"
        );
        assert!(at(48, "claude_settings_json", &good).is_err(), "engine 49");
        assert!(
            at(48, "claude_settings_json", ends).is_err(),
            "engine 49 for an end event too"
        );
        assert!(
            at(49, "codex_config_flags", &good).is_err(),
            "Codex's flags: its hook must not wait"
        );
        assert!(
            at(49, "codex_config_flags", ends).is_err(),
            "Codex's flags: no end either"
        );
        assert!(
            at(49, "claude_settings_json", permission).is_err(),
            "ask_max_s is required"
        );
        for secs in [0, 29, 601, 1800] {
            let bad = format!("ask_max_s = {secs}\n{permission}");
            assert!(at(49, "claude_settings_json", &bad).is_err(), "{secs}");
        }
        for secs in [30, 600] {
            let ok = format!("ask_max_s = {secs}\n{permission}");
            assert!(at(49, "claude_settings_json", &ok).is_ok(), "{secs}");
        }
        let two = format!(
            "ask_max_s = 600\n{permission}[[hooks.event]]\nname = \"Notification\"\nstate = \"blocked\"\nask = \"permission\"\n"
        );
        assert!(
            at(49, "claude_settings_json", &two).is_err(),
            "two permission events"
        );
        let matched = format!(
            "ask_max_s = 600\n{}",
            permission.replace("state", "matcher = \"Bash\"\nstate")
        );
        assert!(
            at(49, "claude_settings_json", &matched).is_err(),
            "a matcher"
        );
        let disagree =
            format!("{ends}[[hooks.event]]\nname = \"Stop\"\nmatcher = \"x\"\nstate = \"idle\"\n");
        assert!(
            at(49, "claude_settings_json", &disagree).is_err(),
            "entries of one name disagree"
        );
        let unknown = "[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nask = \"maybe\"\n";
        assert!(
            at(49, "claude_settings_json", unknown).is_err(),
            "an unknown word"
        );
    }

    /// ADR-0200 layer 1 (t-12291): every shipped manifest still loads, and only Claude Code's asks (its dialog stays usable while the
    /// hook waits; Codex's does not, Amendment A item 2).
    #[test]
    fn shipped_manifests_load_and_only_claude_code_asks() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents");
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|x| x != "toml") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let m = Manifest::parse(&text).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
            if m.kind == "claude-code" {
                let h = m.hooks.as_ref().unwrap();
                assert_eq!(h.ask_max_s, Some(600));
                assert!(h.permission_ask().is_some());
            } else if let Some(h) = &m.hooks {
                assert!(h.ask_max_s.is_none(), "{}", path.display());
                assert!(
                    h.event.iter().all(|e| e.ask.is_none()),
                    "{}",
                    path.display()
                );
            }
            seen += 1;
        }
        assert!(seen > 3, "{seen}");
    }

    /// t-2321: a format given as arguments needs engine 19 and has no flag; a file format still needs `{hooks_file}`.
    #[test]
    fn hooks_given_as_arguments_need_engine_19_and_no_flag() {
        let codex = "[hooks]\nformat = \"codex_config_flags\"\nsession = \"session_id\"\n[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n";
        let at = |engine: u32, tail: &str| {
            Manifest::parse(&format!(
                "{}{tail}",
                BASE.replace("min_engine = 1", &format!("min_engine = {engine}"))
            ))
        };
        let h = at(19, codex).unwrap().hooks.unwrap();
        assert!(h.flag.is_empty());
        assert!(
            at(18, codex).is_err(),
            "an engine-18 manifest cannot ask for it"
        );
        let with_flag = codex.replace(
            "[hooks]\n",
            "[hooks]\nflag = [\"--settings\", \"{hooks_file}\"]\n",
        );
        assert!(
            at(19, &with_flag).is_err(),
            "no flag for an argument format"
        );
        // A file format without a flag is still refused, now that `flag` may be left out.
        assert!(at(
            19,
            &codex.replace("codex_config_flags", "claude_settings_json")
        )
        .is_err());
        // A status line shares the hooks' one file, so it never goes with an argument format.
        let status = "[status_line]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{settings_file}\"]\n[[status_line.window]]\npercent = \"a\"\nresets = \"b\"\nminutes = 300\n";
        assert!(at(19, &format!("{codex}{status}")).is_err());
    }

    /// t-2569: `windows_shell` is `"powershell"` only, needs engine 21, and goes only beside an argument format.
    #[test]
    fn a_windows_hook_shell_is_powershell_beside_an_argument_format_at_engine_21() {
        let codex = "[hooks]\nformat = \"codex_config_flags\"\nwindows_shell = \"powershell\"\nsession = \"session_id\"\n[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n";
        let at = |engine: u32, tail: &str| {
            Manifest::parse(&format!(
                "{}{tail}",
                BASE.replace("min_engine = 1", &format!("min_engine = {engine}"))
            ))
        };
        let h = at(21, codex).unwrap().hooks.unwrap();
        assert_eq!(h.windows_shell.as_deref(), Some("powershell"));
        assert!(
            at(20, codex).is_err(),
            "an engine-20 manifest cannot ask for it"
        );
        assert!(at(21, &codex.replace("\"powershell\"", "\"cmd\"")).is_err());
        let file = codex.replace(
            "format = \"codex_config_flags\"",
            "format = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]",
        );
        assert!(at(21, &file).is_err(), "not beside a file format");
        // Without the key the section reads as before.
        assert!(
            at(19, &codex.replace("windows_shell = \"powershell\"\n", ""))
                .unwrap()
                .hooks
                .unwrap()
                .windows_shell
                .is_none()
        );
    }

    /// t-5183: `windows_shell = "git_bash"` needs engine 26, a hooks file format, and `[status_line] windows_bash_env` (the node finds
    /// the tool's Git Bash as it does for the status line).
    #[test]
    fn a_windows_hook_shell_is_git_bash_beside_a_hooks_file_at_engine_26() {
        let hooks = "[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\nwindows_shell = \"git_bash\"\nsession = \"session_id\"\n[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n";
        let status = "[status_line]\nwindows_bash_env = \"CLAUDE_CODE_GIT_BASH_PATH\"\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{settings_file}\"]\n[[status_line.window]]\npercent = \"a\"\nresets = \"b\"\nminutes = 300\n";
        let at = |engine: u32, tail: &str| {
            Manifest::parse(&format!(
                "{}{tail}",
                BASE.replace("min_engine = 1", &format!("min_engine = {engine}"))
            ))
        };
        let h = at(26, &format!("{hooks}{status}")).unwrap().hooks.unwrap();
        assert_eq!(h.windows_shell.as_deref(), Some("git_bash"));
        assert!(
            at(25, &format!("{hooks}{status}")).is_err(),
            "an engine-25 manifest cannot ask for it"
        );
        assert!(
            at(26, hooks).is_err(),
            "without the status line's bash variable"
        );
        let no_env = status.replace("windows_bash_env = \"CLAUDE_CODE_GIT_BASH_PATH\"\n", "");
        assert!(at(26, &format!("{hooks}{no_env}")).is_err());
        let flags = "[hooks]\nformat = \"codex_config_flags\"\nwindows_shell = \"git_bash\"\n[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n";
        assert!(at(26, flags).is_err(), "not beside an argument format");

        let native = hooks.replace(
            "windows_shell = \"git_bash\"",
            "windows_shell = \"git_bash\"\nwindows_powershell_min_version = [2, 1, 309]",
        );
        let h = at(40, &format!("{native}{status}")).unwrap().hooks.unwrap();
        assert_eq!(h.windows_powershell_min_version, Some([2, 1, 309]));
        assert!(at(39, &format!("{native}{status}")).is_err());
        assert!(at(
            40,
            &format!(
                "{}{status}",
                native.replace("windows_shell = \"git_bash\"\n", "")
            )
        )
        .is_err());
        assert!(at(
            40,
            &format!("{}{status}", native.replace("[2, 1, 309]", "[2, 1]"))
        )
        .is_err());

        let line = "windows_direct = { product = \"K\", min_version = [2, 1, 139] }";
        let shell = "windows_shell = \"git_bash\"\n";
        let direct = hooks.replace(shell, &format!("{shell}{line}\n"));
        let h = at(57, &format!("{direct}{status}")).unwrap().hooks.unwrap();
        let d = h.windows_direct.unwrap();
        assert_eq!((d.product.as_str(), d.min_version), ("K", [2, 1, 139]));
        assert!(at(56, &format!("{direct}{status}")).is_err());
        let bare = direct.replace(shell, "");
        assert!(at(57, &format!("{bare}{status}")).is_err());
        let unnamed = direct.replace("\"K\"", "\"\"");
        assert!(at(57, &format!("{unnamed}{status}")).is_err());
    }

    #[test]
    fn f396_manifest_rejects_nul_in_skills_and_mcp_shared_flag() {
        let bad_skills = "[agent]\nid = \"t\"\nname = \"T\"\ncommand = \"t\"\n[skills]\nflag = [\"--skills\", \"{skills_dir}\\u0000bad\"]\n";
        assert!(Manifest::parse(bad_skills).is_err());
        let bad_mcp = "[agent]\nid = \"t\"\nname = \"T\"\ncommand = \"t\"\n[mcp]\nmethod = \"config_file\"\npath = \".mcp.json\"\nshared_flag = [\"--mcp\", \"{shared_config_file}\\u0000bad\"]\n";
        assert!(Manifest::parse(bad_mcp).is_err());
    }

    #[test]
    fn f482_manifest_rejects_backslash_parent_in_globs() {
        let bad_usage = "[agent]\nid = \"t\"\nname = \"T\"\ncommand = \"t\"\n[usage.file]\nglob = \"{home}/..\\\\..\\\\*.jsonl\"\ncwd = \"c\"\nmodel = \"m\"\ninput = \"i\"\noutput = \"o\"\n";
        assert!(Manifest::parse(bad_usage).is_err());
        let bad_session = "[agent]\nid = \"t\"\nname = \"T\"\ncommand = \"t\"\n[session.file]\nglob = \"{home}/..\\\\..\\\\*.jsonl\"\nid = \"i\"\ncwd = \"c\"\n";
        assert!(Manifest::parse(bad_session).is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod paste_fold_tests {
    use super::*;

    const BASE: &str = "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n";
    const BOX: &str = "input_box = '^─{20,}\\n❯[^\\S\\n]?((?s:.*?))\\n─{20,}$'\n";
    const FOLD: &str = "[paste_fold]\nover = 800\nplaceholder = '\\[Pasted text #[0-9]+\\]'\n";

    fn parse(tail: &str) -> Result<Manifest, ManifestError> {
        // Top-level keys and tables before `[process]`, which would take them in.
        Manifest::parse(&format!("{BASE}{tail}[process]\nlaunch = [\"k\"]\n"))
    }

    /// t-3219: the box holds a text typed at once when it shows exactly that text (whitespace aside), or, for a text longer than
    /// `over` UTF-16 code units, the one placeholder and nothing else. A shorter text never stands behind a placeholder.
    #[test]
    fn a_folded_box_holds_only_a_text_long_enough_to_fold() {
        let m = parse(&format!("{BOX}{FOLD}")).unwrap();
        assert!(m.box_holds("write the\n  tests", "write the tests"));
        assert!(!m.box_holds("write the test", "write the tests"));
        assert!(!m.box_holds("", ""));
        let (long, short) = ("a".repeat(801), "a".repeat(800));
        assert!(m.box_holds("[Pasted text #1]", &long));
        assert!(m.box_holds("  [Pasted text #12] ", &long));
        assert!(!m.box_holds("[Pasted text #1]", &short));
        // Counted as Claude Code counts: a JavaScript string's `length` (401 emoji are 802 code units, 400 are 800).
        assert!(m.box_holds("[Pasted text #1]", &"😀".repeat(401)));
        assert!(!m.box_holds("[Pasted text #1]", &"😀".repeat(400)));
        // Its placeholder counts nothing, so such a text goes into the box in one write; a shorter one may go in two.
        assert!(!m.takes_in_two(&long));
        assert!(m.takes_in_two(&short));
        // Anything beside the one placeholder: someone else's text, a second paste, one of several lines.
        for got in [
            "hi there [Pasted text #2]",
            "[Pasted text #2] more",
            "[Pasted text #1][Pasted text #2]",
            "[Pasted text #1 +3 lines]",
            "[Pasted text #]",
        ] {
            assert!(!m.box_holds(got, &long), "{got}");
        }
        // A kind without `[paste_fold]` never takes a placeholder for the text.
        let plain = parse(BOX).unwrap();
        assert!(plain.paste_fold.is_none());
        assert!(!plain.box_holds("[Pasted text #1]", &long));
        assert!(plain.box_holds(&long, &long));
    }

    /// A kind may say that its box must get a prompt in one write; an engine that would ignore it is not offered the manifest.
    #[test]
    fn a_kind_can_ask_for_one_write() {
        let split = parse(BOX).unwrap();
        assert!(split.takes_in_two("write the tests"));
        let said = format!("{BASE}{BOX}one_write = true\n[process]\nlaunch = [\"k\"]\n");
        let said = said.replace("min_engine = 1\n", "min_engine = 52\n");
        assert!(!Manifest::parse(&said)
            .unwrap()
            .takes_in_two("write the tests"));
        assert!(Manifest::parse(&said.replace("52", "51")).is_err());
    }

    #[test]
    fn paste_fold_is_validated() {
        let fold = parse(&format!("{BOX}{FOLD}")).unwrap().paste_fold.unwrap();
        assert_eq!(fold.over, 800);
        for bad in [
            FOLD.to_string(),
            format!("{BOX}{}", FOLD.replace("800", "0")),
            format!("{BOX}{}", FOLD.replace("800", "1000001")),
            format!(
                "{BOX}{}",
                FOLD.replace("'\\[Pasted text #[0-9]+\\]'", "'.*'")
            ),
            format!(
                "{BOX}{}",
                FOLD.replace("'\\[Pasted text #[0-9]+\\]'", "'(?:x)?'")
            ),
            format!(
                "{BOX}{}",
                FOLD.replace("'\\[Pasted text #[0-9]+\\]'", "'(['")
            ),
        ] {
            assert_eq!(parse(&bad).unwrap_err(), invalid("paste_fold"), "{bad}");
        }
        assert!(parse(&format!("{BOX}{FOLD}extra = 1\n")).is_err());
    }

    /// t-6193: a placeholder that counts its characters (Codex 0.176: `[Pasted Content 1145 chars]`, counted in characters, captured in
    /// `fixtures/codex/typed_pasted*.screen`) holds the text only with its exact count, alone or after the text's own first characters.
    #[test]
    fn a_counted_placeholder_holds_the_text_only_with_its_exact_count() {
        let fold = "[paste_fold]\nover = 1000\nplaceholder = '\\[Pasted Content (?P<chars>[0-9]+) chars\\]'\n";
        let m = parse(&format!("{BOX}{fold}")).unwrap();
        let text = format!("This is a long text. {}", "x".repeat(1124));
        assert_eq!(text.chars().count(), 1145);
        assert!(m.box_holds("[Pasted Content 1145 chars]", &text));
        assert!(m.box_holds("This is a lo[Pasted Content 1133 chars]", &text));
        assert!(m.box_holds("T[Pasted Content 1144 chars]", &text));
        assert!(m.takes_in_two(&text));
        for got in [
            // Another count: someone else's paste, or a part of this text lost.
            "[Pasted Content 1144 chars]",
            "[Pasted Content 1146 chars]",
            "This is a lo[Pasted Content 1132 chars]",
            // Text that is not this text's start, or text after the placeholder.
            "This is b lo[Pasted Content 1133 chars]",
            "hi [Pasted Content 1142 chars]",
            "[Pasted Content 1145 chars] more",
            "[Pasted Content 99999999999999999999999 chars]",
            "This is a lo[Pasted Content 18446744073709551615 chars]",
        ] {
            assert!(!m.box_holds(got, &text), "{got}");
        }
        // Counted in characters, not bytes or UTF-16 code units.
        let mixed = format!("{}éé😀", "y".repeat(1142));
        assert!(m.box_holds("[Pasted Content 1145 chars]", &mixed));
        assert!(!m.box_holds("[Pasted Content 1150 chars]", &mixed));
        // A text the kind does not fold never stands behind one.
        let short = "z".repeat(1000);
        assert!(!m.box_holds("[Pasted Content 1000 chars]", &short));
        assert!(!m.box_holds("zz[Pasted Content 998 chars]", &short));
    }

    /// t-6193: `[waits]` names `blocked` rules of `[[rules]]`, each in one list, and a bounded wait for the box.
    #[test]
    fn waits_name_blocked_rules_and_say_which_screen() {
        let rules = "[[rules]]\nid = \"menu\"\nstate = \"blocked\"\npriority = 900\nregion = \"bottom_lines(3)\"\ncontains = \"Update\"\n\n\
                     [[rules]]\nid = \"first\"\nstate = \"blocked\"\npriority = 900\nregion = \"bottom_lines(3)\"\ncontains = \"Welcome\"\n\n\
                     [[rules]]\nid = \"box\"\nstate = \"idle\"\npriority = 100\nregion = \"bottom_lines(3)\"\ncontains = \">\"\n";
        let with = |waits: &str| {
            Manifest::parse(&format!(
                "{BASE}{waits}[process]\nlaunch = [\"k\"]\n{rules}"
            ))
        };
        let m =
            with("[waits]\nfirst_run = [\"first\"]\nupdate = [\"menu\"]\nready_after_ms = 1500\n")
                .unwrap();
        assert_eq!(m.waits_for("first"), Some(WaitScreen::FirstRun));
        assert_eq!(m.waits_for("menu"), Some(WaitScreen::Update));
        assert_eq!(m.waits_for("box"), None);
        assert_eq!(WaitScreen::FirstRun.reason(), "first_run");
        assert_eq!(WaitScreen::Update.reason(), "update");
        assert_eq!(m.waits.as_ref().unwrap().ready_after_ms, 1500);
        assert_eq!(with("").unwrap().waits_for("first"), None);
        for bad in [
            "[waits]\nfirst_run = [\"box\"]\n",
            "[waits]\nupdate = [\"nowhere\"]\n",
            "[waits]\nfirst_run = [\"menu\"]\nupdate = [\"menu\"]\n",
            "[waits]\nready_after_ms = 10001\n",
        ] {
            assert_eq!(with(bad).unwrap_err(), invalid("waits"), "{bad}");
        }
        assert!(with("[waits]\nlater = 1\n").is_err());
    }

    /// t-3275: the `↑ N more` count of a scrolled box is the screen's own text, so a huge one is refused, never added to the
    /// shown rows unchecked (it overflowed, panicking in debug and wrapping onto a bad slice in release).
    #[test]
    fn a_scrolled_boxs_huge_above_count_is_refused_not_overflowed() {
        let scroll =
            "\n[box_scroll]\nmarker = '─+ ↑ ([0-9]+) more ─{10,}'\nindent = 2\ninset = 4\n";
        let m = parse(&format!("{BOX}{scroll}")).unwrap();
        let side = "─".repeat(20);
        let top = |n: &str| format!("{side} ↑ {n} more {side}");
        let control = format!("{}\n  aa\n  bb\n{side}\n", top("5"));
        let (_, above5, shown5) = m.scrolled_box(&control).expect("the control box is read");
        assert!(
            !m.scrolled_box_holds(above5, &shown5, "aa bb", 80),
            "control"
        );
        let huge = format!("{}\n  aa\n  bb\n{side}\n", top(&usize::MAX.to_string()));
        let (_, above, shown) = m.scrolled_box(&huge).expect("the box is read");
        assert_eq!(above, usize::MAX);
        assert!(!m.scrolled_box_holds(above, &shown, "aa bb", 80));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod update_tests {
    use super::*;

    const BASE: &str = "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"kk\", \"--tui\"]\n";

    fn parse(tail: &str) -> Result<Manifest, ManifestError> {
        Manifest::parse(&format!("{BASE}{tail}"))
    }

    /// ADR-0166: `[update]` is read with its defaults, and a kind without it has none.
    #[test]
    fn the_update_section_is_read_with_its_defaults() {
        assert!(parse("").unwrap().update.is_none());
        let u = parse("[update]\ncommand = [\"kk\", \"update\"]\ncheck = [\"kk\", \"update\", \"--check-only\"]\n")
            .unwrap()
            .update
            .unwrap();
        assert_eq!(u.command, ["kk", "update"]);
        assert_eq!(u.version_argv("kk"), ["kk", "--version"]);
        let pinned = parse("[update]\ncommand = [\"kk\", \"install\", \"kk@1.2.3+build\"]\nversion = [\"kk\", \"-V\"]\n")
            .unwrap()
            .update
            .unwrap();
        assert_eq!(pinned.version_argv("kk"), ["kk", "-V"]);
    }

    /// ADR-0166 (agent-224's rule): every argv starts with the kind's own bare program, and no word can carry a shell character, a space,
    /// a quote, a response file or a path to another program; such a manifest is refused, with no fallback.
    #[test]
    fn an_update_that_runs_anything_but_the_kinds_own_program_plainly_is_refused() {
        for bad in [
            "command = [\"sh\", \"-c\", \"kk update\"]",
            "command = [\"/usr/bin/kk\", \"update\"]",
            "command = [\"kk\"]\ncheck = [\"other\", \"update\"]",
            "command = [\"kk\", \"update\"]\nversion = [\"kk\", \"--version\", \"&&\", \"calc\"]",
            "command = [\"kk\", \"up date\"]",
            "command = [\"kk\", \"update;rm\"]",
            "command = [\"kk\", \"update|x\"]",
            "command = [\"kk\", \"%PATH%\"]",
            "command = [\"kk\", \"\\\"q\\\"\"]",
            "command = [\"kk\", \"@args.txt\"]",
            "command = [\"kk\", \"+x\"]",
            "command = [\"kk\", \"\"]",
            "command = []",
            "command = [\"kk\", \"a\", \"b\", \"c\", \"d\", \"e\", \"f\", \"g\", \"h\"]",
            "command = [\"kk\", \"update\"]\nversion_regex = \"(\"",
            "command = [\"kk\", \"update\"]\nunknown = 1",
        ] {
            assert!(parse(&format!("[update]\n{bad}\n")).is_err(), "{bad}");
        }
        // A launch whose program is a path, or none at all, offers no updater.
        let path = BASE.replace("launch = [\"kk\", \"--tui\"]", "launch = [\"./kk\"]");
        assert!(Manifest::parse(&format!(
            "{path}[update]\ncommand = [\"./kk\", \"update\"]\n"
        ))
        .is_err());
        let none = BASE.replace("launch = [\"kk\", \"--tui\"]", "launch = []");
        assert!(
            Manifest::parse(&format!("{none}[update]\ncommand = [\"kk\", \"update\"]\n")).is_err()
        );
    }

    #[test]
    fn the_version_is_read_from_the_probes_output() {
        let plain = UpdateSpec {
            command: vec!["kk".into()],
            check: vec![],
            version: vec![],
            version_regex: String::new(),
            check_current: String::new(),
            check_available: String::new(),
        };
        assert_eq!(
            plain
                .read_version("\n  2.1.341 (Claude Code)\r\n")
                .as_deref(),
            Some("2.1.341 (Claude Code)")
        );
        assert_eq!(plain.read_version(" \n\t\n"), None);
        let re = UpdateSpec {
            version_regex: r"(\d+\.\d+\.\d+)".into(),
            ..plain.clone()
        };
        assert_eq!(
            re.read_version("codex-cli 0.175.0\n").as_deref(),
            Some("0.175.0")
        );
        assert_eq!(re.read_version("no version here"), None);
        assert_eq!(
            plain.read_version(&"9".repeat(200)).map(|v| v.len()),
            Some(64)
        );
    }

    /// The shipped manifests that name an updater pass these rules.
    #[test]
    fn the_shipped_updaters_follow_the_rules() {
        for (file, program) in [
            ("claude-code.toml", "claude"),
            ("codex.toml", "codex"),
            ("wrongstack.toml", "wstack"),
            ("antigravity.toml", "agy"),
        ] {
            let src = std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../manifests/agents")
                    .join(file),
            )
            .unwrap();
            let m = Manifest::parse(&src).unwrap();
            let u = m
                .update
                .as_ref()
                .unwrap_or_else(|| panic!("{file} has no [update]"));
            assert_eq!(u.command[0], program, "{file}");
            if file == "wrongstack.toml" {
                assert_eq!(
                    u.read_version("WrongStack 1.8.8\n").as_deref(),
                    Some("1.8.8")
                );
                assert_eq!(u.read_version("WrongStack 1.8.8-rc"), None);
                let read = |s| u.checked_latest("1.8.8", s);
                assert_eq!(
                    read("You are on the latest version: v1.8.8").as_deref(),
                    Some("1.8.8")
                );
                assert_eq!(
                    read("Update available: v1.8.8 → v1.8.10").as_deref(),
                    Some("1.8.10")
                );
                for other in [
                    "You are on the latest version: v1.8.7",
                    "Update available: v1.8.8 → v1.8.7",
                    "Update available: v1.8.8 → v1.8.8",
                    "Update available: v1.8.8 → v1.8.10-beta",
                    "Update available: v1.8.8 → v1.8.9 extra",
                    "Update available: v1.8.7 → v1.8.10",
                    "Update available: v1.8.8 → v1.8.9999999999999999999",
                ] {
                    assert_eq!(read(other), None, "{other}");
                }
            }
        }
    }
}
