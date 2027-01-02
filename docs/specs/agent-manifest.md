# Agent manifest (L1) format

One file per agent kind: `manifests/agents/<kind>.toml`. Manifests are data; the engine in
`agora-adapters` interprets them. Detection rules must be evidence-based: captured from real screens and
covered by fixtures under `manifests/agents/fixtures/<kind>/`.
Fixtures are replayed at 120x40 unless their filename specifies the capture size:
`<name>@<cols>x<rows>.screen`, with a matching `<name>@<cols>x<rows>.expect`.
Keep the raw captured bytes and use the original terminal size so wrapping and clipping are tested.

**Where agent kinds come from.** The `agora` binary carries every `manifests/agents/*.toml` of the repository it was built from
as built-in defaults (`agora-node::manifests::BUILT_IN`, compiled in with `include_str!`; fixtures are not), so a fresh install
offers every shipped agent with nothing copied. It also has a built-in `shell` kind made on the machine itself, not from a
file: the user's shell (`$SHELL` when it names a file, else `sh`; on Windows `%ComSpec%`, else `cmd.exe`), so a fresh node can
always open a terminal. The node then reads its manifests folder (`<AGORA_HOME>/manifests`, or
`agora node run --manifests DIR`; `agora adapter install` writes there too): a file whose `kind` matches a built-in one replaces
it, a file with a new `kind` adds one. A built-in kind cannot be removed, only replaced. The one exception (t-15503): a file that is an
unchanged copy of a manifest an earlier release shipped (byte for byte, carriage returns removed, listed in `manifests/released.txt`,
made by `scripts/released-manifests.sh` from the release tags) and older than the built-in manifest of its kind does not replace it: the
built-in one is used, the file is left where it is, the node says so once in its log and `agora doctor` as information. Changing over to
a new version so needs nothing from the person. To pin an older manifest on purpose, change one byte of the copy (a comment will do): a
changed file replaces the built-in kind as before, and `agora update`, `agora doctor` and the node's log name it when it is older, with
`agora manifests set-aside KIND`, which renames it to `<file>.older-<version>` (never deleted, never over another file) so the built-in
one is used. A copy from a release newer than the program (after a downgrade) is not in its list and still replaces the built-in kind. A file that does not parse is skipped
and named by `agora doctor`, and the built-in kind it meant to replace stays. The folder is read again before agents are listed
or started, so a new or changed file needs no restart. `agora doctor` lists each kind with where it came from (built in, or the
folder) and the program it looks for. A kind is "installed" when that program (the L3 adapter command, else the ACP `argv[0]`,
else `process.launch[0]`) is found as a file in the node's own `PATH` (the environment the node was started in, not the user's current
shell) or, when the manifest names a path, exists there. On Windows, a bare name with no extension that has no `.exe` but a
`.com`, `.bat` or `.cmd` of that name (`npx`, most npm global commands) is started by that file's full path, for all three
levels, looked up where the standard library looks and never in the agent's project folder; it is installed when that file
exists. A found file without the owner's execute bit is "broken" (`agent-broken`, ADR-0087 rung 1): there, but starting it would fail. Doctor runs nothing and reads nothing from the program, and shows no agent version because no manifest has a version command yet. A new shipped manifest must be added to `BUILT_IN`; a test fails until it is.

**Updated detection rules (ADR-0117 Amendment A).** A machine whose policy file says `manifests.updates = on` (off by default; any
other value keeps it off and is a line not understood; the node reads the line when it starts, so a change takes a node restart)
takes newer detection rules for a built-in kind without a new program. They
come in the signed detection-rule list: an SSHSIG by the release key under `agora-detection-rules`, checked under the machine's
pinned release key and its own record of the newest list it accepted (`<AGORA_HOME>/agents/detection-rules-state.json`), and kept
in `<AGORA_HOME>/detection-rules.json` only when it opens. With the policy off nothing is kept or read. The node checks the kept
list again each time it reads its manifests. From a usable list it takes, for each built-in kind with an entry, only `[detection]`,
`[[anchor]]` and `[[rules]]`, and only when the entry's `manifest_version` is newer than the built-in one and this engine reads it
(`agora_adapters::rules_update::apply`). The order is registry, built-in, signed update, manifests folder, so a folder file of the
same kind still replaces the whole kind. A list that expired, does not open or whose record is ahead of it leaves the built-in rules
in force and never stops a kind from loading: the node says so once at start and `agora doctor` names why (`rules-list-*`). An
entry for a built-in kind that is not used, other than one that is only not newer, is named too (`rules-list-entry`); an entry for
a kind that is not built in (a registry or folder kind, or none) is ignored. `agora doctor` and
`agora agent explain` show a kind with updated rules as "built in, with updated screen rules". A release publishes the list beside
its manifest (`agora-detection-rules.json` and `.sig`). `agora update` keeps it, only under the policy, after an update and, at
most once a day, on the newest release; a refused list is reported and the kept one stays. `agora hub releases add` keeps it beside
the release. How the hub offers it to its nodes is step 6 S4.

**The ACP registry's kinds (ADR-0092).** Under the built-in kinds the binary also carries the converted agents of the ACP registry,
`manifests/agents/registry/*.toml` (`agora-node::manifests::REGISTRY`), each of kind `registry-<registry id>`. They load first, so a
built-in or folder file of the same `kind` replaces one, and a registry kind whose id is the name of a hand-made kind (built in or
from the folder) is not offered at all (`antigravity-acp` covers `registry-antigravity-acp`). They are untested in Agora: the window
marks them "Untested" (a kind named `registry-*`; no manifest field and no protocol change), lists the ones a machine cannot find
under Settings → Agents, "Add an agent", with the version, licence and repository from the catalog built into the window, and leaves
those out of the Start window. Their program is the ACP `argv[0]`: `npx` or `uvx` for a package (which fetches the pinned version
when the agent first starts), else the registry's own program name. `agora doctor` counts them in one line (`registry-kinds`: how
many, how many can start, and how many of those download the agent at the first start) instead of one line per kind.
No registry kind has a launch option, so none can skip
permission questions (ADR-0092 decision 5). A registry kind (by origin, not by name) whose program is a package runner (`npx`, `uvx`) is
started from the hub only by a signed start, and the node's policy can switch registry kinds off (`agents.registry = off`, `agents.registry.deny`): both in
`docs/specs/protocol.md`, "ACP registry kinds". Such a kind's package runner never starts in the project (#1150): the bridge starts it
in a new, empty folder for each start, `<data>/runner/<agent id>.<random>` (a confined agent gets a write grant to that folder, as to its worktree; its earlier folders are removed in the background, bounded; one it cannot finish stays as `….left`, counted by `agora doctor`), so a project's `.npmrc`, `package.json`,
`node_modules`, `uv.toml`, `pyproject.toml` or `.python-version` cannot change what the pinned version resolves to, while the owner's
user and global npm and uv configuration still apply; the agent gets the project as ACP's session `cwd`. What is and is not covered:
`docs/security/threat-model.md`, T52.

```toml
kind = "example-agent"          # stable id, lowercase, used in protocol and UI
display_name = "Example Agent"  # brand name, not translated
provider = "example-provider"   # ADR-0123: who serves its models, [a-z0-9-] at most 32; omit when it can use many
version = "2026.11.06.1"        # manifest version
min_engine = 2                  # 57 with `[hooks] windows_direct` (t-19338), 56 with `[mcp] unasked_rule` (ADR-0213), 55 with `[hooks] tool` (ADR-0161 Amendment B, t-15492), 54 with `[sessions] format = "document"` (ADR-0154 Amendment A), 53 with `[resume]` holding only `continue` (ADR-0060 Amendment A, item 4), 52 with `one_write`, 51 with `[host] answers` (ADR-0190 Amendment C, t-12314), 49 with `[[hooks.event]] ask` or `[hooks] ask_max_s` (ADR-0200 layer 1, t-12291), 48 with `[process] end_own_scope` (t-11976), 47 with `[paste]` (ADR-0199), 46 with `[host] features_path` (ADR-0190 Amendment B), 45 with `[[launch.option]] off_args` (t-11427), 44 with two `credential_fd_env` entries or `credential_fd_first` (t-6741), 42 with `[host]` (ADR-0190), 41 with `[resume] fork_args` (ADR-0118 Amendment D), 40 with `[hooks] windows_powershell_min_version` (t-6723), 39 with `[update] check_current`/`check_available` (ADR-0181), 38 with `[sessions] append_system_prompt` (ADR-0182), 37 with `[sessions] id_filename` (ADR-0179), 36 with `[sessions] id_after` (ADR-0154, t-6786), 35 with `[quota.command]` (ADR-0091 Amendment A, t-6515), 34 with `[hooks] stand` (ADR-0175, t-6331), 33 with `[[hooks.event]] mail` (ADR-0175, t-6330), 32 with `[hooks] settings` (t-6321), 30 with `[reply] person_result_type` (t-5520 S4b), 29 with `[transcript] format = "wrongstack.jsonl.v1"` (ADR-0168, t-5520), 28 with `[transcript] format = "codex.rollout.v1"` (ADR-0168, t-5520), 27 with `[transcript]` (ADR-0168, t-5520), 26 with `[hooks] windows_shell = "git_bash"` (t-5183), 25 with `[accounts] credential_fd_env` (ADR-0162, t-5251), 24 with `[skills] env = "WRONGSTACK_SKILLS_DIRS"` (t-4539), 22 with `[mcp] shared_in_config` (t-2318), 21 with `[hooks] windows_shell` (t-2569), 20 with `[skills] layout = "codex_plugin_cache"` (t-2316), 19 with `[hooks] format = "codex_config_flags"` (t-2321), 18 with `[status_line] windows_bash_env` (t-823), 17 with `[skills] env` or `layout = "skills_folder"` (M8.4), 13 with `install_dirs` (#1262), 12 with `[accounts] default_login` (ADR-0149), 11 with `[mcp] server_flag` (ADR-0122), 10 with [status_line] (ADR-0091), 9 with [[anchor]] (ADR-0117), 8 with `state = "hold"` rules (ADR-0117), 7 with `[mcp] shared_flag` (ADR-0122), 6 with `[structured] allow_always` (ADR-0101), 5 with `[quota]` (ADR-0091), 4 with `[accounts] credential_env` (ADR-0084), 3 with [[launch.setting]] (ADR-0066), 2 with [[launch.option]] (ADR-0059); 1 otherwise
install_dirs = ["~/.example/bin"]  # where the tool's own installer puts its program (see "Install folders" below)

[process]
names = ["example-agent", "exa"]        # foreground process names (ADR-0094): a plain terminal running one runs this kind
launch = ["example-agent"]              # default argv
env = { EXAMPLE_NO_UPDATE_CHECK = "1" }

# ADR-0059: choices made when an agent starts (see "Launch options" below).
[[launch.option]]
id = "skip-permissions"                 # what a start names and a device signs: a-z, 0-9, `-`, at most 32
label = "option-skip-permissions"       # Fluent message id the windows show
args = ["--dangerously-skip-permissions"]   # added to the launch command (or the ACP server command)
skips_permissions = true                # the agent acts without asking; default false

# ADR-0066: values chosen when an agent starts (see "Launch settings" below).
[[launch.setting]]
id = "effort"                           # same rules as an option id, and never one an option has
label = "setting-effort"                # Fluent message id the windows show
args = ["--effort", "{value}"]          # `{value}` is replaced by the chosen value, inside that argument
values = ["low", "medium", "high"]      # optional: the values a start may choose; empty means any plain value
default = "medium"                      # optional: what the tool uses when nothing is chosen (display only)

[accounts]
config_dir_env = "EXAMPLE_HOME"         # ADR-0134: the variable pointing the agent at its whole configuration folder; with it the owner
                                        # can make accounts on the node (`agora node account`), each in its own folder. Only a kind whose
                                        # real releases were checked to keep everything there; same name rules as credential_env, and
                                        # never one of its names (refused: `accounts.config_dir_env`)
login = ["example-agent", "login"]      # ADR-0134: run on the node in the owner's terminal, in the account's folder (`... account login`)
status = ["example-agent", "whoami"]    # ADR-0134: exit 0 = signed in, other = needs login, no answer within 15 s = unknown
# ADR-0084 (min_engine 4): the environment variables the agent reads for its login, the one `agora doctor` suggests first. Only
# names checked on a real version of the agent. Up to 8 names of at most 64 characters: a letter or `_`, then letters, digits or `_`;
# not a name the system needs (`PATH`, `HOME`, ...) and not `AGORA_*`; no duplicates. A manifest that breaks this is refused.
credential_env = ["EXAMPLE_API_TOKEN"]
# ADR-0162 (b) (min_engine 25): the login the agent reads from an inherited descriptor, and the variable that names it. At most one (two
# from engine 44, t-6741: a start still passes one, `credential_fd_first` when listed, else the first in credential_env's order, and
# sets the other nowhere); the
# key is one of credential_env, the variable follows the same name rules and names no login or folder. Only a variable checked on a
# real version of the agent.
# credential_fd_env = { EXAMPLE_API_TOKEN = "EXAMPLE_API_TOKEN_FD" }
# t-6741 (min_engine 44): with two logins above, the one that goes on the pipe when both are listed (what the tool itself takes, checked
# on a real release); without it, the first in credential_env's order (never the order the policy lists them in).
# credential_fd_first = "EXAMPLE_API_TOKEN"

[structured]
acp = { argv = ["example-agent", "--acp"] }   # present = L2 available (run through `agora acp-bridge`, see adapter-protocol.md)
# allow_always = false                        # ADR-0101 (min_engine 6): never offer the person "Allow always" for this kind. Set
#                                             # only for a kind a check on a real version found to keep such an answer beyond its
#                                             # session; absent = offered when the agent offers `allow_always` and the policy allows
# adapter = "example-agent-adapter"           # present = L3 package from the registry

[mcp]
# How the node hands the agent its own mesh MCP server (docs/specs/mesh-tools.md).
method = "config_file"                  # config_file | cli_flag | env
path = ".mcp.json"                      # config_file, cli_flag: inside the agent's worktree
format = "json"                         # only json for now
# flag = ["--mcp-config", "{config_file}"]   # cli_flag: appended to the launch command; `path` is optional (omit it when the
#                                              # flags carry the whole server and no file is needed)
# Placeholders: {worktree} {socket} {mcp_command} {config_file} and the quoted-TOML forms {socket_toml} {mcp_command_toml}
# (for agents that take `-c key=value` overrides, such as Codex).
# shared_flag = ["--mcp-config", "{shared_config_file}"]   # ADR-0122 (min_engine 7): how the agent takes a second JSON file with the
#                                              # owner's shared MCP servers, appended only when it gets any; the node writes that
#                                              # file outside the worktree, readable by its user only (it may hold secrets), and
#                                              # removes it when the agent ends. A kind without it gets no shared MCP server.
# server_flag = ["-c", "mcp_servers.{server_name}.command={server_command_toml}", ...]   # ADR-0122 decision 5 (min_engine 11): for a
#                                              # kind that takes servers as flags (Codex), the flags for one shared server that runs
#                                              # a program, repeated per server: {server_name} (a-z0-9-), {server_command_toml},
#                                              # {server_args_toml} (a TOML array), {server_env_toml} (an inline table). Instead of
#                                              # shared_flag, never with it. The node still writes the servers' file as its own record
#                                              # (not given to the agent) and makes the flags from it, again before a restart, after
#                                              # what was revoked since was taken out. No secret is ever among the values: a server
#                                              # that names one is given as the node's launcher or bridge.
# server_url_flag = ["-c", "mcp_servers.{server_name}.url={server_url_toml}", ...]   # the same for a server at a URL:
#                                              # {server_name}, {server_url_toml}, {server_headers_toml}; without it, no URL server.
# unasked_rule = "mcp__agora-mesh__{tool}"    # ADR-0213 (min_engine 56): how a permission rule of the tool's own settings names one
#                                              # tool of the mesh server: ends with `{tool}`, after the server's own name
#                                              # (`agora-mesh`); the rest a-zA-Z0-9_-. only. Only with
#                                              # [hooks] format = "claude_settings_json". The node writes such rules only where the
#                                              # machine's policy says `mesh.unasked_tools = messages`, for its own list of tools.
# shared_in_config = true                     # ADR-0122 Amendment C (min_engine 22): the kind takes one MCP file only (given its
#                                              # `flag` twice, the last replaces the first: WrongStack's --mcp-config). An agent that
#                                              # gets shared servers is given one file of the node's own, outside the worktree and
#                                              # readable by its user only, holding `agora-mesh` (made by the same code as the
#                                              # worktree file) and the shared servers; {config_file} in `flag` names it instead of
#                                              # the worktree file, which is still written. Without shared servers the launch is as
#                                              # without the key. A relaunch names the one file while it is there after the restart's
#                                              # pruning, else the worktree file. Only with method = "cli_flag", format = "json", a
#                                              # `path` and a `flag` naming {config_file}; never with shared_flag or server_flag.
# [mcp.env]                                  # env: variables set for the agent
# AGORA_MCP_SOCKET = "{socket}"

[detection]
# ADR-0117 decision 1 (optional; older engines ignore it and detect as without it): how long a screen reading must hold before it
# changes the state. Working -> idle (or done) only after every check for idle_confirm_ms read it (any other reading drops it);
# blocked -> anything else only after no blocked rule matched for blocked_hold_ms, and the person's input to the terminal ends that
# hold at once. Working and blocked readings apply at once. While a change waits, the next check is at the minimum interval (100 ms).
# The node's facts and the agent's own reports bypass it. 0 (or no table) is "at once".
# idle_confirm_ms = 300                      # 0..=2000
# blocked_hold_ms = 800                      # 0..=5000; needs idle_confirm_ms > 0 (rest after a hold is confirmed too)

[skills]
# ADR-0122 step 5 (optional; older engines ignore it): how the kind loads a folder of the owner's shared skills. The node writes the
# folder under its own data folder (outside the worktree), appends `flag` only when the agent gets a skill, and removes the folder
# when the agent ends. A kind without it gets no shared skill. Placeholder: {skills_dir}.
# layout = "claude_plugin"                   # `.claude-plugin/plugin.json` ({"name":"shared-with-agents"}) and `skills/<name>/<files>`
# flag = ["--plugin-dir", "{skills_dir}"]
# A kind started through an adapter (`[adapter]` or `[structured]`) has no command line of its own: it names a variable instead of
# `flag` (min_engine 17), one of a closed list in the engine, each with its layout. The node sets it to the folder when the agent gets
# a skill. The manifest may not set that variable itself (`[adapter]`/`[structured.acp]` env, `[accounts] credential_env` or
# `config_dir_env`), nor may it be one the node passes or sets (the inherited set, the temporary folder, `GIT_*`, `AGORA_*`). Before
# every restart the folder is written again with only the skills still given, so it holds nothing else.
# layout = "skills_folder"                   # `skills/<name>/<files>` and nothing else
# env = "OPENCODE_CONFIG_DIR"                # opencode: read as one more configuration folder (probed with opencode-ai 1.19.6)
# env = "WRONGSTACK_SKILLS_DIRS"             # WrongStack (structured): the node names the folder's `skills/` in it, which WrongStack
#                                            # reads as `<value>/<name>/SKILL.md` (probed with 1.8.3, min_engine 24, t-4539)
# A terminal kind may take the same layout through its flag, naming the `skills/` folder in it (min_engine 17):
# layout = "skills_folder"
# flag = ["--skills-dir", "{skills_dir}/skills"]   # WrongStack: reads `<folder>/<name>/SKILL.md` (probed with 1.8.3, t-2398)
# ADR-0122 Amendment B (min_engine 20): a kind whose only loader is its own plugin cache. The folder is `<plugin>/<version>/` there,
# `<version>` a hash of the skills
# (`.codex-plugin/plugin.json` with only the plugin's `name`, `version` and `"skills": "./skills/"`, written by the node, then
# `skills/<name>/<files>`), and `flag` names the plugin as {plugin_id} (`<plugin>@<marketplace>`), never a folder; only that
# placeholder is replaced, so the flag may hold a TOML table's braces. A skill holding a file the tool reads as metadata or policy
# (`agents/...`, `SKILL.json`, a dot-file; compared without case) is not given (`share.refused`, `skill_policy_file`).
# layout = "codex_plugin_cache"
# flag = ["-c", "plugins={\"{plugin_id}\"={enabled=true}}"]

[hooks]
# ADR-0118 (optional; older engines ignore it): the agent's hooks report its state through `agora agent report`. A kind with it is
# given AGORA_AGENT_SOCKET and AGORA_REPORT_TOKEN at each launch (docs/specs/mesh-tools.md). The node writes the hooks file
# ({hooks_file}, `<data>/hooks/<agent>.json`, owner-only, removed when the agent ends) and appends `flag`; not for a confined agent
# and, on Windows, only with `windows_shell`.
format = "claude_settings_json"         # the writer of the hooks file
flag = ["--settings", "{hooks_file}"]   # added to the launch command (none for "codex_config_flags")
# windows_shell = "powershell"          # "codex_config_flags" only: on Windows the tool runs hooks in PowerShell (min_engine 21)
# windows_shell = "git_bash"            # a hooks file: on Windows the tool runs hooks in Git Bash (min_engine 26, needs
#                                       # `[status_line] windows_bash_env`)
session = "session_id"                  # optional: dotted path in the hook's input JSON that holds the session id
# settings = { promptSuggestionEnabled = false }  # "claude_settings_json" only (min_engine 32, t-6321): fixed on/off settings
#                                       # written into the run's file beside the hooks; names of A-Za-z0-9, at most 16, never
#                                       # `hooks` or `statusLine`
trust_ms = 5000                         # 1000..=60000: how long the screen must read another state before it replaces a report
# stand = "async_rewake"                # min_engine 34 (ADR-0175, t-6331): stand by in `Stop` for the run's next direct item;
# stand_max_s = 1800                    # "async_rewake" (claude_settings_json) or "blocking_stop" (codex_config_flags), 60..=1800 s
# ask_max_s = 600                      # min_engine 49 (ADR-0200 layer 1, t-12291): how long a permission prompt's card waits, 30..=600 s;
#                                       # required with an event whose `ask` is "permission", refused without one
# tool = "tool_name"                    # min_engine 55 (ADR-0161 Amendment B): dotted paths in the hook's input JSON that hold the
# call = "tool_use_id"                  # tool's name and, optional, the call's id; needs an event with `call` "start" and one with "end"
# ended_tools = ["Bash"]                # min_engine 55, 1..=32 names: for a tool that does not say the end of every call, the tools whose
#                                       # end it says; only they are shown, and a call that begins ends the one before it

[[hooks.event]]
name = "UserPromptSubmit"
state = "working"                       # working | blocked | idle | done
# mail = "context"                      # min_engine 33 (ADR-0175, t-6330): "context" adds the node's fixed line of unread mesh mail to
#                                       # the model's context; "stop" blocks the end of the turn with it (one event name at most)
# ask = "permission"                    # min_engine 49 (ADR-0200 layer 1, t-12291), "claude_settings_json" only: this event's hook
#                                       # brings the tool's permission prompt to the window and waits for the person; "end" marks an
#                                       # event whose report ends an open prompt (the tool moved on)

[resume]
argv = ["example-agent", "--resume", "{session_id}"]

[sessions]                              # ADR-0154: where the tool keeps its earlier sessions, offered in the start window
glob = "{config_dir}/sessions/*.jsonl"   # {home}/... or {config_dir}/...; an account's folder replaces config_dir
config_dir = "{home}/.example"
id = "sessionId"                        # dotted paths in the first line (that `select`, if set, names) with both
cwd = "cwd"
time = "timestamp"                      # optional: that line's RFC 3339 start
title = true                            # optional: the person's first message (by [reply]) is the title
title_skip = ["<"]                      # optional: not a title when it starts so
launch_args = true                      # optional: launch options and settings follow [resume] argv on a picked session
append_system_prompt = true            # optional, requires launch_args, engine 38. Pass --append-system-prompt and one literal argument on start and resume. Earlier conversation instructions may still apply.

[session]                               # ADR-0060: how the node learns the agent's own session id (one of the two ways)
id_args = ["--session-id", "{session_id}"]   # the node chooses the id (a v4 UUID) and adds these to the first launch
# [session.file]                        # or: read it from the first line of the session file the agent writes
# glob = "{home}/.example/sessions/*.jsonl"
# select = { path = "type", equals = "session_meta" }
# id = "payload.id"
# cwd = "payload.cwd"

[usage]
source = "file"                         # file is read by the node today (ADR-0042); otel | adapter | none are reserved
quota_profiles = ["example-provider/pro", "example-provider/max"]

[usage.file]                            # ADR-0042: the file the agent writes its own usage to, one JSON object per line
glob = "{home}/.example/sessions/*/*.jsonl"   # must start with {home}/; `*` matches within one path component
format = "jsonl"                        # only jsonl
select = { path = "type", equals = "assistant" }   # a line must have this to count (optional)
cwd = "cwd"                             # dotted path of the working directory the file records
model = "message.model"                 # the latest value seen on any line is used for later usage lines
input = "message.usage.input_tokens"
output = "message.usage.output_tokens"
# cache_read = "..."; cache_write = "..."   # prompt-side tokens counted into input
# dedupe = "message.id"                 # a usage line whose id was seen before is skipped
mode = "delta"                          # delta: each line adds; total: each line is the session's running total
# session = "session_id"                # min_engine = 50: the session a line was written for, as the line records it (see Usage files)
# copy = "forkedFrom"                   # min_engine = 50: a line with a value here is a copy of an earlier session's line: adds nothing

[usage.model_map]
# agent-reported model id → models.dev provider/model id (ADR-0021). The node reports the mapped id with the agent's usage (from the
# usage file and from an adapter); an id not listed is reported as given. At most 256 entries; each id at most 128 bytes, no spaces;
# the value is exactly `provider/model`. A map outside these bounds makes the manifest invalid (`usage.model_map`).
"example-large" = "example-provider/example-large-2026"

# Screen rules: fallback state detection from the live bottom of the buffer.
[[rules]]
id = "permission_prompt"
state = "blocked"
priority = 900
region = "bottom_lines(8)"
all = [{ contains = "Allow" }, { regex = '\[y/n\]' }]

[[rules]]
id = "spinner"
state = "working"
priority = 800
region = "title"
regex = '^[⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏] '
```

**Shared helpers.** A terminal or structured kind can set `end_own_scope = false` under `[process]` (`min_engine = 48`
or later). Either explicit boolean needs engine 48. The default is true. On Linux, a stop normally ends processes left in
the agent's scope after two seconds. False skips that final step for the entire scope, including detached processes used
by this agent alone. It leaves the ordinary stop of the agent and its process group in place. The node logs the skip.

Run shared helpers outside the agent's scope, under independent ownership. The two WrongStack kinds opt out while
their helpers can still serve other clients. On Windows the whole job still ends regardless of this setting. On macOS
there is no Linux scope to clean up. Measured on Linux with WrongStack 1.8.19 (2026-12-22): its helpers end 1 to 5 s after their
last client when an agent of Agora started them, and the scope with them; one a WrongStack outside Agora started stays 300 s.
Ending the scope at the stop would end helpers another agent uses. Not measured on Windows and macOS.

`[process] names` (ADR-0094) are the program names this kind runs as, the executable's file name the system reports for a process
(`claude`, `claude.exe`): at most 8, each 1 to 64 bytes with no `/`, `\\`, space, control or hidden character, and not `.` or `..`
(`process.names` otherwise). When a person starts one by hand in a plain terminal (a `shell` agent), the node sees it as that
terminal's foreground program (its foreground process group, looked at every 2 s while the terminal is watched, not idle or running something, every 10 s otherwise; never its
screen, its arguments or its path) and reads the terminal with this kind's screen rules until it ends; the shell stays a shell (same
id, kind, ledger entry and resume) and the mark grants nothing (skip-permissions rules apply only to agents started as a kind). Linux
reports at most 15 characters of a name, the one the program was started by; macOS reports the executable file's name, so a program
started through a link is listed under its file's name too (Claude Code's npm install runs `claude.exe`; its native installer's
version-numbered file is not recognised). A renamed program is not recognised. Windows has no foreground group for a pseudoconsole: there
the program in front is the shell's newest direct child, followed down through shells (`cmd`, `pwsh`, `powershell`, `sh`, `bash`), and
the name is the image's file name without `.exe`, compared ignoring ASCII case (ADR-0094 Amendment A). An agent installed as an npm `.cmd`/`.ps1` shim runs as `node`
and is not recognised, and a program started in the background stays marked while the prompt is in front.

A manifest that lists no `[process] names` is matched by the program of its ACP launch (`[structured] acp argv[0]`) when that is a plain
file name and not a shell, interpreter or package runner (the converter's list of forbidden programs): a kind converted from the ACP
registry (`registry-goose` runs `goose`) is recognised without a change to its generated manifest, while one launched with `npx` or `uvx`
runs as the runtime and is not. Such a kind may carry `[[rules]]` for its program's own terminal screen: they are read only while a Shell
runs the program (the node never starts the kind in a terminal of its own), so it needs no `[[ready]]` rules, and its captured screens
are checked like a terminal kind's. Without them the Shell is marked with the kind and shows no state. `opencode-acp` has them, from
opencode 2.4.3's own screens.

Common validation: `kind` is at most 64 ASCII characters and `min_engine` starts at 1. `display_name` is non-empty visible text on
one line (no terminal controls or hidden formatting). A terminal manifest has a non-empty `process.launch`; only a manifest driven
by `[adapter]` or `[structured] acp` may omit it. Every command
argv a manifest declares (`process.launch`, `adapter.command`, structured ACP `argv`, and the resume variants) names a non-empty
non-whitespace program first and contains no NUL; later arguments may be empty or whitespace. Session-id arguments and MCP flag
arguments contain no NUL too.
Environment names, including `[mcp.env]`, are non-empty and contain neither `=` nor NUL, and values contain no NUL. MCP config paths
contain no NUL.

Engine details (`agora-adapters`):
- A rule matches when its own `contains`/`regex` (if present) match, every `all` condition matches, at least one
  `any` condition matches (if `any` is non-empty), and no `not` condition matches. A rule needs at least one
  positive condition; a rule with only `not` is rejected.
- `bottom_lines(n)` is the literal bottom `n` rows of the screen grid (agents that draw at the bottom fill it);
  `bottom_non_empty_lines(n)` is the last `n` rows that contain text. Neither ever includes scrollback.
- A `contains` phrase of more than one word also matches when the region wraps it: runs of whitespace, line breaks included, count as one
  space (so "Yes, I trust this folder" is found when a narrow terminal puts "folder" on the next row). Only whitespace is collapsed;
  regexes still see the rows as they are. Whitespace at either end of a phrase is kept as one space and asks for a boundary there
  (`" build done "` is not found in "prebuild done"); a line break counts as one, and so do the start and end of the region, so a
  padded phrase, one word included, is still found when it wraps or stands at the start or end of the region.
- Regexes match per line (`^`/`$` are line anchors), use a linear-time engine (no catastrophic backtracking),
  and are size-limited: each compiles within 256 KiB (one Unicode `\w` takes about 50 KB, so five fit) and its match cache stays
  within 256 KiB. The node compiles every regex when it loads a manifest and keeps a detector for each agent of the kind, so a
  manifest has at most 64 rules in each of `[[rules]]`, `[[ready]]` and `[[typed]]`, 16 conditions (`all`, `any` and `not`
  together) in a rule, and 32 regexes in all (rules, conditions, anchors and `input_box`); past any of these it is not loaded
  (`rules`, `rules[i].conditions`, `regexes`, `rules[i].regex`). The costliest manifest these allow takes about 20 MiB per agent
  (G005, t-570); the shipped manifests use at most 7 rules, 8 conditions, 5 regexes and 10.7 KB.
- `state = "hold"` (ADR-0117 decision 2, `min_engine = 8`): when a hold rule is the highest-priority matching rule, detection stops there and the state stays as it is (the node keeps the state, drops a change the timing gate was confirming, and types nothing into that screen). It is for a full-screen view (a transcript viewer, a picker) whose old text lower rules would read. A hold rule must rank below every `blocked` rule of the manifest (a permission question drawn over the view still reads as blocked), and is not allowed in `[[ready]]` or `[[typed]]`. `agora agent explain` says "held by rule X"; a fixture expecting it says `hold <rule id>`.
- Anchored regions (ADR-0117 decision 3, `min_engine = 9`): `[[anchor]]` tables (`id` of `a-z0-9_`, at most 32; `regex`, matched
  against each row on its own with the rule regex limits; `search`, how many rows from the bottom to look in, 1..=200, default 40; at
  most 8 anchors, ids unique) name rows of the live screen, found bottom row first. A `[[rules]]` region can then be `below(a)` (every
  row under the lowest row matching `a`), `above(a, n)` (the `n` non-empty rows right above it, `n` 1..=200) or `between(a, b)` (the
  rows strictly between the lowest row matching `b` and the lowest row matching `a` above it); anchor rows are not in the region.
  Anchors are looked for in the screen grid only, never scrollback. An anchor that is not found makes its regions absent: no rule
  reading them matches (even a regex that matches empty text), and `agora agent explain` says the anchor is not on the screen. An
  unknown anchor in a region refuses the manifest. Anchored regions are for `[[rules]]` only, never `[[ready]]`, `[[typed]]` or
  `input_box`, which gate typing a prompt. Each check takes one snapshot of the bottom rows (the largest `search` plus the largest
  `above` count, never more than the screen has) and cuts every anchored region from it; `above` reads on up the live screen when
  blank rows leave it short of its `n` non-empty rows.
  ```toml
  [[anchor]]
  id = "box_top"
  regex = '^╭─'
  [[anchor]]
  id = "box_bottom"
  regex = '^╰─'
  [[rules]]
  id = "permission_in_box"
  state = "blocked"
  priority = 900
  region = "between(box_top, box_bottom)"
  contains = "Do you want"
  ```
- Ties in priority are broken by file order. No matching rule means "no opinion", not `idle`. A shipped manifest never relies on that order to choose a state: on every captured screen, the matching rules at the highest matching priority say one state (`crates/agora-adapters/tests/shipped_manifests.rs`, ADR-0117 decision 5).
- Sections the engine does not interpret yet are ignored, so newer manifests still load; unknown keys inside
  `[[rules]]` are an error. `min_engine` above the engine's version is rejected; from engine 17 it is read before anything else, so
  a value the engine cannot read in a newer manifest is refused as too new (`engine_too_old`), not as malformed. An engine-16 node
  refuses a manifest using `skills_folder` as a parse error, not engine_too_old.
- Detection interval is adaptive (`Pacer`): every terminal starts at 100 ms and backs off up to 2 s while the state
  is stable, whether anyone watches it or not. A pending state change uses the 100 ms minimum interval.

Rule semantics: highest-priority matching rule wins; `all` = AND, `any` = OR, `not` = exclusion; regions are
`title`, `bottom_lines(n)`, `bottom_non_empty_lines(n)` (and, with engine 9, the anchored regions). A state an ACP agent or an adapter
reports always overrides rule results. A state a terminal agent's hooks report (ADR-0118) is applied at once and corrected by the
rules: a rule reading `blocked` replaces it at once; a reported `blocked` holds until input is written and the rules then read
another state, or they read the same other state for `[hooks] trust_ms`; a reported `working`, `idle` or `done` gives way only to
`trust_ms` of a different reading (rules reading `idle` agree with a reported `done`, and while the run's `Stop` report stands by,
ADR-0175, rules reading `working` agree with a reported `idle` or `done`).

`agora agent explain KIND --file SCREEN [--size COLSxROWS] [--manifests DIR]` shows how these rules read a captured screen,
offline (no node, no socket): the kind is loaded as the node loads it (registry, built-in, then the manifests folder), the file is
replayed on a terminal of `--size`, of the size its name carries (`trust@24x20.screen`) or 120x40, and every rule is listed in the
order detection reads them with the first condition that kept it from matching (its own text, `all[i]`, the `any` list, `not[i]`),
then the decision. `Detector::explain` decides exactly as `Detector::detect` (checked on every shipped fixture); it is not on the
detection path. The region text it prints has control characters replaced and is cut to 40 lines of 200 characters; a file over
16 MiB is refused. A kind with no screen rules (an ACP agent, `shell`) says so. A manifests-folder file the node would skip (it
cannot be read or parsed) is named on stderr with the reason before the report, since the kind then falls back to the built-in one
or is unknown. A state an ACP agent or an adapter reports still wins over every rule shown; a hook's report is corrected by them.

`[[ready]]` (ADR-0057, optional): rules of the same shape with `state = "idle"` that match only an empty input box waiting for a
request, stricter than an `idle` rule (whose prompt marker can also be the selected row of a menu or dialog). The node types a helper's
first prompt only when a fresh look at the live screen matches them and the kind's rules detect idle; a kind without them never gets
a first prompt typed for it (the prompt is left for the user). Every shipped terminal manifest has them, and the fixture test checks
that they match the captured idle and answered screens and nothing else (including a `menu.screen` that an `idle` rule matches).
`[[typed]]` (same shape, `state = "idle"`) match an input box that holds typed text with no dialog or menu on screen, with the
footer anchored to the lines right under the box (not anywhere on screen); the node refuses a prompt that contains a text these rules
require (`contains` in the rule, `all` or `any`; compared ignoring case and with every run of whitespace as one space, see
`mesh-tools.md`; a marker given only as a regex is not checked against the prompt), and the top-level
`input_box` is a multi-line regex over `bottom_non_empty_lines(12)` whose first capture group is the box's text: before pressing
Enter on a helper's first prompt the node needs both, with the box holding exactly that prompt. Engine 23 (`min_engine = 23`) supports
two additional composer shapes. A pattern with a multiline first capture can name a single-line alternative `agora_plain`. The node
keeps the width check when the ready screen matches that alternative. A bordered composer can name `agora_frame_top` and
`agora_frame_bottom` through their right corners, `agora_frame_rows` for every intervening row, and `agora_frame_prompt` for the prompt
marker in its first row. The node requires matching border columns, reads the whole interior before typing, and compares all its rows
before pressing Enter. The `typed.screen` fixtures are
constructed from the captured idle screens with text in the box (a capture of that moment is not kept); the test checks that
`[[typed]]` matches them and nothing else and that `input_box` reads exactly the typed text.

How the text gets into the box: a program can be busy when its empty box shows, and open a dialog before it reads its input, whose keys
the typed letters would then be. So the node looks once more right before the first byte, writes only if nothing else was written to the
terminal since, and sends the first character alone: as a paste (`ESC[200~` … `ESC[201~`) where the program has pastes on (DECSET 2004),
as a key where not. The rest is typed in one write only when the idle screen shows exactly those first characters in the box.
The node waits up to one second for a notice after startup, 10 seconds for a prompt during startup and 60 seconds for a
helper's first prompt. Otherwise it sends no Enter. During startup, if only the first characters went out, no dialog appeared
and nobody else wrote, the answer is `not_ready`. The next try continues from those characters. For `typed`, check the box
before doing anything else. A text that starts with a sign other than `[`
sends its first word, typed, because one sign alone may be a shortcut (`?`, `@`). A text longer than `[paste_fold] over` goes in one write
where the placeholder does not count its characters. `one_write = true` (`min_engine = 52`) asks for one write always, for a kind whose
box joins a pasted character and typed ones in some other way, or when that is not known (Claude Code and Antigravity today): only the
look before is left then, and a dialog that opens after it can still take the text. A first character whose rest was given up stays in the
box as the node's own: as long as nothing but a focus report was written to the terminal since, the next text the startup rule types
deletes it first. So `input_box` must also read a box of one character; whether the `[[typed]]` rules know that frame does not matter for
it.

After startup a prompt is typed as before, text and then Enter 150 ms later. When a person typed in between, no Enter comes: the text stands
among their letters, theirs to send, and the answer is `agent.blocked`, `reason = typed`. A program that is just ending its turn may read
both in one go, take them for a paste and make a line break of the Enter (t-17908). So for a kind with `input_box` the node keeps looking at
the live bottom after that Enter, for at most ten minutes. It presses Enter once more, twice at most, when the box holds exactly what the
node typed (several prompts one below the other count as one), the screen is idle in two looks 0.5 s apart, one second has passed since the
last Enter and nobody else wrote to the terminal (what a window's terminal sends by itself, a focus or mouse report or an answer to a query,
is no writing); it looks once more right before the key. A key or a paste of a person ends this, a question or a running turn gets no key.
The prompt's answer waits up to 3 s for the box to let the text go, and nothing else on its connection waits with it; a text that still
stands there then is `agent.blocked`, `reason = typed`.

`[paste_fold]` (t-3219, optional; older engines ignore it) is for a kind whose box folds a long text typed into it at once into one
placeholder: `over` (1 to 1,000,000) is the longest text the box still shows as it is, counted in UTF-16 code units as a JavaScript
string's `length`, and `placeholder` is a regex the whole of the box's text (as `input_box` captures it, trimmed) matches when it holds
one such placeholder and nothing else; it must compile and must not match empty text, and the manifest needs `input_box`
(`paste_fold` otherwise). For a text longer than `over`, the box holds the text when it shows exactly that placeholder; for any text,
when it shows exactly the text, as before. A shorter text never stands behind a placeholder, so one in the box is someone else's paste,
and text beside it (`hi [Pasted text #2]`) is someone else's too: no Enter in either case. Claude Code folds more than 800 code units
into `[Pasted text #N]` and puts `paste again to expand` under the box in place of the mode footer, which its `typed_pasted_box` rule
reads (`typed_pasted.screen` and `typed_pasted_after_text.screen` are captures of Claude Code 2.1.337, started with a placeholder API
key and nothing sent; `typed_pasted.text` is the text typed). Without the table, such a text is typed but never entered (`agent.blocked`,
`reason = typed`), and it stays in the box for the person. Enter on Claude Code's placeholder submits the whole text, wrapped in
`<pasted_content>` tags. The run-bound reviewed input of ADR-0153 does not take a placeholder: its box must show exactly the text.

A placeholder with a group named `chars` (t-6193, engine 31) counts the characters it stands for (Unicode scalar values): the box holds
the text when the count is exactly the text's, and also when the placeholder follows the text's own first characters (as typed, line
breaks as spaces) and the two together make the text. Codex 0.176 folds a text of more than 1000 characters typed at once into
`[Pasted Content N chars]` (`over = 1000`, `placeholder = '\[Pasted Content (?P<chars>[0-9]+) chars\]'`) and now and then shows the
first characters before it (`typed_pasted_prefix.screen`: `This is a fixture text for a ter[Pasted Content 1113 chars]`, 32 + 1113 =
1145); one Enter submits the whole text. Older engines read such a placeholder as before, alone and with any count. After its Enter, a
helper's first prompt whose box still holds the text gets Enter again, bounded (`mesh-tools.md`).

`[waits]` (t-6193, engine 31, optional; older engines ignore it) names the screens that wait for the person before the input box can be
used: `first_run` and `update` are lists of `[[rules]]` ids, each a `blocked` rule and in one list only (`waits` otherwise), for the
kind's first-run screens (a sign-in, a color scheme picker, terms) and its own update offer. While the
rule that decides the state is one of them, nothing is typed; a prompt refused then says `agent.blocked` with `reason = first_run` or
`update` (never `not_ready`, "still starting"), and a helper's first prompt waits up to 10 minutes for the person instead of 120 seconds.
`ready_after_ms` (0 to 10000, default 0) is how long the empty box must keep showing (`[[ready]]`, one look every 100 ms) before a prompt
is typed into it, for a kind that may cover a just-shown box with such a screen: Codex 0.176 shows its update menu about 0.3 s after its
box when it already knows of a newer version (`update_menu_0176.screen`), and a key typed into that menu could choose "Update now",
which runs `npm install -g @openai/codex`; Codex's is 1500. agy 1.5.29's first-run screens, captured with a new home folder, are its
sign-in menu, a color scheme picker and a terms and data-use screen (`first_run_*.screen`, `sign_in.screen`). Its one-time "Auto is now
the default agent mode … esc to dismiss" notice over the first empty box is not one: text typed then goes into the box
(`idle_banner_1529.screen`, `typed@120x40.screen`).

The startup check (ADR-0145, never ADR-0153's exact one) also reads the live bottom over the screen's whole height, not only the twelve
rows `input_box` and the rules read per frame (t-3275): a box taller than those rows is read whole there, and when the per-frame rules read
no state, the state rules (`bottom_lines` and `bottom_non_empty_lines` ones) read it from its top rule down. The box read is the bottom-most
one, a `[[typed]]` rule must match from its top rule down (its `not` conditions over the whole read), and it must hold the text as above.
`[box_scroll]` (t-3275, optional; older engines ignore it) is for a kind whose box scrolls a text taller than it can show to its last
rows: `marker` is a regex the whole of the box's top rule then matches, its first capture the number of wrapped rows above the ones
shown; the rows follow it, each indented by `indent` (0 to 16) spaces, down to a plain rule (`─` only, at least 20); the box wraps at the
terminal's width less `inset` (1 to 16) columns. The marker must compile, have a capture and not match empty text, and the manifest needs
`input_box` (`box_scroll` otherwise). Such a box holds the text only when its rows are exactly the last rows of the node's own greedy word
wrap of the text (line breaks and tabs typed as spaces) and the count in its rule is exactly the rest; a text whose wrap is in any doubt
(a character not one column wide, a word wider than the box, two spaces together, a space at an end) is never held, and it stays in the
box. The rows above are never read: only text typed into the box between the ready look and the node's own write could hide there. The
state rules may read nothing on such a box (its prompt row is gone): only for it may Enter follow an unknown state, two looks in a row.
Claude Code draws `─── ↑ N more ───` and indents its rows two columns, wrapping at the width less four (`scrolled_*.screen`, captures of
Claude Code 2.1.337 with a placeholder API key; `scrolled_*.text` are the texts typed); its `typed_scrolled_box` rule reads that box.

Every `[[typed]]` rule must need a regex to match (#1150): its own `regex`, or a `regex` in `all`, not empty. A regex only in `any`
does not count (a phrase beside it can match instead), nor one only in `not` (it only excludes); a rule without one is refused as
`typed[i].regex`, and a manifest file with such a rule is not loaded. Why: phrases are found with whitespace collapsed, so a prompt that
holds a footer word the box breaks in its middle (`Entersend`, wrapped after `Enter`) reads as the footer `Enter send` once typed,
and the prompt check above does not see it (`Entersend` is not `Enter send`). Regexes see the rows as they are. Validation can only
check that the regex is there: write it so it needs the footer whole on one row, at its place right under the box, as the shipped
manifests do.

## Launch settings (ADR-0066)

`[[launch.setting]]` (engine 3) declares a value chosen when an agent starts: `model`, `effort`, `mode` or another id. A start gives
`(id, value)` pairs (`AgentStart`/`AgentLaunch.settings`); the node checks each against its own manifest and adds the setting's `args`,
with every `{value}` replaced by the value, after the options' arguments, in the manifest's order (so wherever the options go: the
launch command, or the end of `[structured] acp.argv`). The window gets the id, the label, the listed values and the default
(`AgentKind.settings`), never the arguments.

The value is never put through a shell and can never become a flag or a second argument: it must be a plain value (an ASCII letter
or digit first, then letters, digits and `. _ : / @ + -`, at most 128), and one of `values` when the manifest lists them; otherwise
`agent.setting_invalid {kind, setting}` and nothing starts. A setting the manifest does not declare, or one named twice, is
`agent.setting_unknown {kind, setting}`.

Validation: at most 8 settings; ids follow the option id rules and never repeat an option's id; `label` a Fluent message id (the
shipped manifests' labels must be in `locales/en/web.ftl` and `tui.ftl`, checked by `shipped_manifests.rs`); `args` from one to eight
non-empty arguments without NUL, at least one with `{value}`, none a known "do not ask" spelling; at most 32 `values`, each a plain
value and none repeated; `default` one a start could choose; unknown keys are an error. The shipped Claude Code and Codex manifests
declare `model` and `effort`, checked against those tools' own `--help`; WrongStack's declares `provider`, `model` and `effort`, as
its own `--version --json` lists them (t-10413).

The session ledger records launch settings. On a terminal conversation resume after a node restart, a kind with
`[sessions] launch_args = true` gets its saved provider, model and effort if each still passes the current manifest's checks
(ADR-0179). When the saved provider does not pass, its model is left out too. The node logs omissions. A new conversation uses the
defaults. Permission options need fresh confirmation.


## Manifests converted from the ACP registry (ADR-0092)
The package entry it writes is a draft of an entry in the signed agent-package list; the differences are in `docs/specs/agent-packages.md`.
`registry_convert` (`crates/agora-adapters`, run through `cargo run -p agora-adapters --example registry_convert -- <registry clone> <dir>`)
turns one registry `agent.json` into `registry-<id>.toml` (an L2 `[structured] acp` manifest, never a launch option) and a package entry
(`<id>.package.json`, ADR-0087 shape plus `tested = false`). `npx` becomes `npx --yes PKG@VERSION ARGS`, `uvx` becomes `uvx PKG==VERSION ARGS`,
`binary` becomes a `binary-download` installer with per-platform URL and SHA-256 (`installable = false` when one is missing). Skips are
reason codes (`registry.bad_token`, `registry.skips_permissions`, `registry.forbidden_executable` (a shell or interpreter as the executable), `registry.bad_field`, `registry.no_supported_distribution`, ...). Generated files start with a
header saying so and are never edited by hand. Nodes never read the registry.

## Ready agent presets (ADR-0096)
A ready agent ("Helper" in the window) is a preset, not a manifest: it names agent kinds and never a command line, so it needs no core
code per kind. The bundled one is `manifests/agents/presets/helper.json` (JSON, read by the web window at build time; the node does not
read it, and its manifest folders take only `*.toml`):

```json
{ "format": 1, "id": "helper", "kinds": ["wrongstack-acp", "opencode-acp", "claude-code", "codex"],
  "folder": "project", "settings": {}, "instruction": "..." }
```

- `kinds`: in order of preference; on a machine the kind last started for this preset there (if still installed) is preselected, else
  the first one the machine has installed. Names only (`[a-z0-9][a-z0-9_-]*`, never `shell`), at most 8.
- `folder`: `project` (the project's folder) or `workspace` (a separate workspace where the folder is a git checkout).
- `settings`: `[[launch.setting]]` ids and values (`model`, `effort`, ...), used only where the chosen kind lists the setting and allows
  the value; plain tokens only.
- `instruction`: the agent's first message (at most 2000 characters, control and direction characters removed), sent by the window with
  the ordinary `AgentPrompt` once the new agent is in the view and between turns. Only a kind with a conversation (ACP or adapter) gets it:
  the node types a prompt into a terminal agent at once (no wait for its first idle screen), so a terminal kind starts without it.
- There is no field for launch options: skipping permissions is never part of a preset (decision 4).

A person's own presets have the same fields plus `name`, are kept in the browser (Settings → Helper) and are validated on every read.
Starting a preset is the ordinary signed start (`AgentLaunch`); no message or capability was added for it.

## How a kind takes an image (`[paste]`, ADR-0199)

`[paste]` (`min_engine = 47`) says what a window does with an image the person pastes or drops for an agent of this kind. A kind without
it says nothing, which a window reads as `none`. The node lists the answer in `agent.kinds`
(`AgentKind.paste_image`, `paste_image_prefix`). A kind without `[paste]` reports `acp` when it launches structured (an ACP agent, an adapter, or any kind from the ACP registry: the bridge sends image content to an agent that advertises it and the file's path as text to one that does not), and nothing otherwise, which a window reads as `none`: for a terminal kind it is never a guess. A node below engine 47 reports nothing for any kind.

```toml
[paste]
image = "path"        # "path", "acp" or "none"
image_prefix = "@"    # optional, `path` only: typed before the quoted path; at most 8 characters of [A-Za-z0-9@#/._-]
```

- `path`: the node writes the image to a file of its own (`<data>/attachments/<agent>/`, `agent.attach`) and the window types the quoted path
  into the agent's prompt, after the prefix. For a tool that reads an image from a path in its prompt.
- `acp`: the image goes to the agent as ACP image content when its `initialize` says `promptCapabilities.image`, and as the file's path in
  the text when it does not.
- `none`: the kind takes no image, and nothing is offered.
- A key the node does not know, a value other than these, a prefix of anything but `[A-Za-z0-9@#/._-]` (so no space, quote, `;`, `|`, `$`
  or backtick) or longer than 8, a prefix with anything but `path`, or `[paste]` under an engine before 47 refuses the manifest. The window applies
  the same rule to the prefix it receives and drops one that fails it. Shipped: Claude Code and Codex `path` (the documented behaviour; the
  real-turn check on a person's machine is still to do), WrongStack `none` until its next release takes paths is confirmed, the ACP
  kinds `acp`.

## Launch options (ADR-0059)

`[[launch.option]]` (engine 2, so a manifest with one says `min_engine = 2`) declares named choices the start window offers. A start
names the ids it chose (`AgentStart`/`AgentLaunch.launch_options`); the node adds each option's `args`, in the manifest's order, after
the launch command (`[process] launch`, or `[resume] argv` when the agent is resumed) and before the `[mcp]` flags; for a structured
kind they are added to the end of `[structured] acp.argv`, the ACP server command. The arguments never leave the node: the window gets
the id, the label and `skips_permissions` (`AgentKind.launch_options`).

Validation: at most 8 options; ids unique, lowercase ASCII letters, digits and `-` (at most 32); `label` a Fluent message id (the
shipped manifests' labels must be in `locales/en/web.ftl` and `tui.ftl`, checked by `shipped_manifests.rs`); `args` from one to eight
non-empty arguments without NUL; an option whose arguments contain a known "do not ask" spelling (`--dangerously-*`, `--yolo`,
`--yolo-*`) must say `skips_permissions = true`; unknown keys are an error.

`off_args` (engine 45, only with `skips_permissions = true`; no "do not ask" spelling; same limits as `args`) are the arguments that turn the
option off. Every launch of a terminal agent (a start, a helper's start, a restart, a resume) adds them for every such option the run
does not have, so a tool whose own settings or session turn auto-approve on does not use it in a run whose person did not choose it
(ADR-0059: asking is the default; t-12586).

An option with `skips_permissions = true` makes the agent act without asking. The window never preselects it and asks before it is
used; the node allows it only as its owner's `skip_permissions` policy says (`forbid`, `allow`, `confined_only`; docs/specs/protocol.md)
and refuses it for helpers an agent starts (ADR-0057). A shipped manifest declares only a flag checked on a real version of the
agent, with that version in a comment; a flag that was not checked is not declared.

Manifests in this repository: `claude-code` and `codex` (screens captured from the real agents, `manifests/agents/fixtures/`); `wrongstack` and `wrongstack-acp` ship too (`manifests/agents/`). `crates/agora-adapters/tests/shipped_manifests.rs` checks every shipped manifest against its captured screens.

## Install folders (`install_dirs`, #1262)

`install_dirs` (`min_engine = 13`) names at most four folders in the user's home where the tool's own installer puts its program, for
example WrongStack's `~/.wrongstack/bin`. Each is `~/` followed by plain path components (letters, digits, `.`, `_`, `-`; no `.` or `..`
component), at most 200 bytes, so it can name nothing outside the home. It is never a folder of secrets (`~/.ssh`, `~/.gnupg`,
`~/.aws`, `~/.kube`, `~/.docker`, `~/.azure`, `~/.config/gcloud`, `~/.config/gh`), a folder in one or one that holds one, nor the node's
own `~/.agora`: such a manifest is refused, and a folder whose real path leads to a secret one (a link) is not searched, since a
confined agent started by a full path may read its program's folder. The node looks for the kind's program (the first word of
`[process] launch`, `[structured] acp`'s `argv` or `[adapter] command`) first where `agora agent install` put it, then on its own
`PATH`, and only then in these folders. A program found there is started by its full path, as a terminal agent, through the ACP bridge
and for a sign-in, and the kind counts as installed. This matters when a tool's installer adds its folder to the `PATH` only in a shell
start file such as `~/.bashrc`, which a node started from a service or a non-interactive shell does not read.

## Default login (`[accounts].default_login`, ADR-0149)

`default_login = "claude_auth_status"` (`min_engine = 12`) enables a signed owner
query of the default configuration's login. The node runs `[accounts].status` from
its own data directory with the same configured Claude directory and executable as
the ordinary launch. The status command names the launch executable as its first
argument. The manifest declares its configuration variable in `[accounts].config_dir_env`
or `[status_line].config_dir_env`. The probe receives no input or declared API credentials and takes only
bounded JSON output. A relative configuration override or a launch that supplies a
credential outside the default login cannot identify a subscription through the
probe. The shipped Claude Code manifest uses `claude auth status --json`.

## Plan limits (`[quota]`, ADR-0091)
`[quota]` (`min_engine = 5`, only with `[usage.file]`) says where a selected usage line (the `select` of `[usage.file]` decides which) reports
how much of a plan window is used. Each `[[quota.window]]` (at most 4) has three dotted JSON paths, each at most 128 characters:
`percent` (a number, rounded and clamped to 0..100), `minutes` (the window's length, a whole number from 1 to 525 600) and `resets` (a Unix
time: seconds, or milliseconds when the value is 100 000 000 000 or more; both are read). All three must be numbers on the line, else the
window is skipped (unknown, never guessed). An optional `at` path (`[quota] at = "timestamp"`, an RFC 3339 string) names the line's own time:
when a file is read from its start (a resumed session), only the newest report of each window is sent, stamped with that time (else the file's
modification time), never later than now, so an old report is not shown as new; lines appended later are stamped with the read time. The node names the window from its length (`five_hour` for 300, `seven_day` for 10 080,
`minutes:<n>` otherwise), never from a key such as `primary`, bounds `resets` (not more than a day ago, not more than 31 days ahead; else
the observation is dropped) and sends `AgentQuotaObserved` when the numbers change, at most one per tool and window every 5 seconds. Nothing
else on the line is read for this: credits, balances, plan names and account ids stay in the file. Only the agent's own file counts (the
rule for tokens). A copy of the `codex` manifest in the node's manifests folder replaces the built-in one (see "Where agent kinds come from"), so a copy
made before `[quota]` existed gives no plan limits; the node prints one line at start for each folder file that replaces a built-in kind. Shipped for `codex` (`rate_limits.primary` and `.secondary`; the secondary may be missing).

### A command the tool offers (`[quota.command]`, ADR-0091 Amendment A)
`[quota.command]` (`min_engine = 35`, instead of `[[quota.window]]` and `at`, and without needing `[usage.file]`) reads the windows from a
command's JSON output. `argv` is the kind's own program (it must be the first word of `[process] launch`, else of `[structured] acp.argv`, else of `[adapter] command`: ADR-0091 Amendment B) and its arguments, at most 16, none
empty. `select` is the dotted path of the windows' array; a key written `name[]` takes every element of the array there
(`command.data.groups[].buckets[]`). Each window gives exactly one of `percent` (0 to 100) and `remaining_fraction` (0 to 1, read as
`(1 − fraction) × 100` used; outside 0..1 the window is skipped), exactly one of `minutes` (as for `[quota]`) and `window` (a word of the
tool's: `5h` is 300 minutes, `weekly` 10 080; any other word skips the window), and `resets` (an RFC 3339 time, or a Unix time as for
`[quota]`). At most 32 windows of one output are read. The node runs the command only while an agent of the kind runs, at most once every
5 minutes for the command (not per agent, and kinds that name the same command share one run, each getting the reading) and off its supervision loop: without a shell, no standard input, its error output dropped, in the
person's home, with the node's environment as an agent of the kind gets it (no run's report socket or token), killed after 10 seconds; a failed exit, a timeout or more than 64 KiB of output is no reading,
and it is not tried sooner. Only the three numbers per window are kept, and the output itself is never stored, logged or sent; the
observations go through the same bounds as a file's with `source = "command"`. Shipped for `antigravity` and `antigravity-acp` (`agy usage --json`).

## Plan limits from a status line (`[status_line]`, ADR-0091 step 4)
`[status_line]` (`min_engine = 10`) is for a tool that gives its status line command the plan windows on standard input (Claude Code's
`rate_limits`). The node writes a settings file for each launch (`<data>/hooks/<agent>.json`, owner-only; the same file as `[hooks]`
when the kind has both, which then must name the same `flag`) whose only keys are `statusLine` (and `hooks`), and adds `flag` with
`{settings_file}` to the launch. The status line command is `agora agent statusline --window MINUTES:PERCENT:RESETS ... [--chain COMMAND]`:
it reads the input (at most 1 MiB), sends only each window's share used and reset time to the agent's socket (`agora/report_quota`,
`docs/specs/mesh-tools.md`) and runs the person's own status line command with the same input, giving back what it prints and its exit
code; with none it prints nothing. Fields:
- `format` (`claude_settings_json`) and `flag` (holds `{settings_file}`).
- `[[status_line.window]]` (1 to 4): `percent` and `resets` dotted paths of `A-Za-z0-9_` words (at most 128 characters; they go into a
  shell command), and `minutes`, the window's length (1 to 525 600), which names it as for `[quota]`. `resets` is read as for `[quota]`.
- `config_dir_env`, `config_dir`, `user_settings`: where the person's own settings are, to chain their status line: the folder in that
  environment variable (as the node sees it), else `config_dir` (`~/...` or absolute), and in it the file `user_settings` (a plain name).
  Only that user-level file is read, at each launch: a project's settings are the repository's, and running a command from them would go
  around the tool's own trust check, so a project-level status line is replaced, not chained, while the reporter runs. Only a `type =
  "command"` line is chained; its `padding` and `refreshInterval` are kept.
On Windows, `windows_bash_env` (`min_engine = 18`) opts this format into Git Bash
selection with PowerShell fallback. It names the tool's documented Git Bash override
variable. Windows uses a status line only, with the original user-level command
passed as text to the selected shell. The same file flag is used.
No file is written without a mesh endpoint, with `agents.self_report = off`, or for a confined
agent where the system cannot grant one file (it is then given read only, with the node's program). The shipped `claude-code` manifest
maps the five-hour and seven-day subscription windows. On Linux, Claude Code 2.1.334 invoked the Agora 0.3.51 reporter after a live
response, it sent both windows over a local socket, and the chained status line displayed. Each window can be absent, including before
the first response. A node-local copy of the manifest needs the same mapping to report these windows.

## The default login's identity (`[login_identity]`, ADR-0156 note 9)

`[login_identity]` (no `min_engine`: older engines ignore the table) says where the tool's own configuration names the account of its
default login, so the node can see that the login changed:

```toml
[login_identity]
file = "{home}/.codex/auth.json"   # `{home}/` and a relative path below it, no `..`, at most 128 characters
key = "tokens.account_id"          # a dotted JSON path to a string (or whole number), at most 128 characters
```

The node reads the file (a regular file of at most 4 MiB, opened without waiting, at most once a minute per kind) and keeps a **keyed hash** of the value in a node-only file
(`<data>/quota-login`, mode 0600, with a random key beside it); the value itself is never stored, logged or sent, and the hash never
leaves the node. It is per node: it cannot tell that two machines hold the same login. A kind without the table, a file or key that
is missing, or a value that is not a string or number has no identity, and its default-login readings stay `mixed`. With one, a
reading of the default login counts for the owner's group (or the machine's own entry) as before while the identity has not changed;
after a change, such readings are `mixed` until the owner signs the default login's route again (ADR-0156 note 9). The shipped
`claude-code` (`oauthAccount.accountUuid` of `~/.claude.json`) and `codex` (`tokens.account_id` of `~/.codex/auth.json`) have it;
`antigravity` names no readable account, so it has none.

## Usage files (ADR-0042)
The node follows the files of a running terminal agent whose kind has `[usage.file]`: a file belongs to the agent when it was touched after
the agent started and the directory it records (`cwd`) is the agent's worktree (until a line says it, usage lines wait, at most 1000).
A file whose tokens one agent counted is that agent's: no other agent counts it, and after its owner ended the claim holds against the
agents that were its peers then (an agent started later may reuse the path). When another live agent reads the same files (same glob)
in the same folder as written (ADR-0052), the folder cannot tell their sessions apart: then a file's tokens count for an agent only when
its name holds the agent's own session id (at least 8 characters; Claude Code's `<id>.jsonl`, Codex's `rollout-…-<id>.jsonl`). An
agent whose id is not known reads such files for the tool's plan windows only and counts no tokens; a file read that way stays so,
also after the peer has gone, until the agent's id names it (then it is read from its start, unless this agent counted it before:
nothing is counted twice). Two Codex agents in one folder get no id from
`[session.file]`, so their tokens are not counted: a session is counted for nobody rather than for two. A kind with `session`
(`min_engine = 50`, t-12333) also has a file not named after the agent's id counted for it, when the newest line there that names a
session (a copy names none) names the agent's id: Claude Code 2.1.352 moves a running conversation into a new file, named after a new
id, and keeps the process's own id in every line's `session_id`. Only the lines that name the agent's id count from such a file, and
with `copy` a line copied from an earlier session (Claude Code's `forkedFrom`) adds nothing in any file. Not seen as peers: two kinds
whose different globs match the same files, or one folder spelled two ways. Limits:
4 files per agent, 1 MiB read per second per agent, lines over 256 KiB skipped, files looked for every 5 seconds. A line that does not
parse or lacks the numbers adds nothing. Usage is reported as `AgentUsageReported`. Shipped for `claude-code` (`delta`, de-duplicated by
`message.id`, with `session` and `copy`) and `codex` (`total`).

## Last reply (`[reply]`, ADR-0150)

`min_engine = 14`. How the node reads an agent's last reply from the session file its `[usage.file]` names (the same file the usage
reader binds to the run, so `[reply]` needs `[usage.file]`), for the window's **Copy last reply**:

```toml
[reply]
select = { path = "type", equals = "message_appended" }  # a record that holds one message
role = "message.role"                                    # its role
person = "user"                                          # the person's role
agent = "assistant"                                      # the agent's role
parts = "message.content"                                # its content: a string, or a list of parts
text_type = "text"                                       # the agent's text part type (default "text")
text = "text"                                            # at this path in the part (default "text")
time = "ts"                                              # optional: the record's RFC 3339 time
```

With `min_engine = 15` a manifest can set `person_text_type` when the person's text uses another part type. It defaults to
`text_type` when omitted. Codex uses `person_text_type = "input_text"` and `text_type = "output_text"`.

With `min_engine = 16` a manifest can tell the tool's own notices written in the person's role from the person's messages:

```toml
person_origin = { path = "origin.kind", equals = "human" }  # present and different: not the person's (absent: the person's)
person_skip_flags = ["isMeta", "isCompactSummary"]          # any of these JSON `true`: not the person's (at most 4)
```

Such a record neither starts a new reply nor ends one. A record without the `person_origin` path counts as the person's, so versions
that write no origin keep the plain rule. Claude Code uses both (`origin.kind` is `task-notification` for a background task's end,
`peer` for a helper's report; `isMeta` marks skill text and reminders; checked on 2.1.334, keys only).

With `min_engine = 30` a manifest can name the part type of tool output in the person's role, `person_result_type = "tool_result"`: a
message of the person's role holding such a part is not the person's, whatever text is beside it, so it neither starts a reply nor ends
one. WrongStack uses it: 1.8 sometimes writes a note of its own (a text part, with no origin) beside its tool results in one message.

The reply is the agent's text after the person's last message that has text in it (a message of the person's holding only tool
output does not count), its text parts joined in order: never thinking, tool calls or tool output. At most 256 KiB, cut at the end;
read from the start of the person's last turn, which the node looks for back from the end of the file 8 MiB at a time and at most
64 MiB back (a turn that began further back, or a line cut by a step that grows past 16 MiB, gives no reply). Start with the newest
readable file. If it contains a person turn whose reply is pending,
there is no reply to copy. If it has neither a reply nor a person turn, the node can look in an older file bound to that run.
Paths and part types are at most 128 bytes, and `person` differs from `agent`. `AgentKind.last_reply` says a kind has it.

## A terminal agent's conversation (`[transcript]`, ADR-0168)

`min_engine = 27`, and only beside `[usage.file]` and `[reply]`. It names the format of the session file the usage reader binds to the
run, so the node can show a terminal agent's conversation in a Chat view, read from that file:

```toml
[transcript]
format = "claude-code.jsonl.v1"   # one of the formats this engine reads ("claude-code.jsonl.v1", "codex.rollout.v1", "wrongstack.jsonl.v1"); any other name refuses the manifest
```

Each format is one parser in the node, chosen by name. No code is written per agent, only per file format, so a new agent that writes
a known format needs only its manifest. The person's turns are told from the tool's own notices by the kind's `[reply]` rules, so the
Chat view and **Copy last reply** agree on what the person said. Engine 27 reads `claude-code.jsonl.v1`, engine 28 also reads
`codex.rollout.v1`, and engine 29 also reads `wrongstack.jsonl.v1`. A later engine that adds a format adds its name, and a manifest naming it needs that engine.

- `claude-code.jsonl.v1`: the records `[reply] select` names, one message each. The person's are the person's message or tool results
  (`tool_result` parts, each the end of its call); the agent's are `text`, `thinking` and `tool_use` parts. A record of one result
  whose `toolUseResult` holds `filePath` and `structuredPatch` hunks (`oldStart`, `oldLines`, `newStart`, `newLines`, `lines`; an
  Edit, or a Write over a file that was there) also gives that file's diff, which the window shows under the call's row. A record
  with any field of another type gives no diff.
- `codex.rollout.v1`: only `response_item` records. A `message` is the person's (Codex's own notices aside: text opening with a tag such
  as `<environment_context>`, or `# AGENTS.md`) or the agent's `[reply] text_type` parts. A `reasoning` with `summary` text is a
  thought. A `function_call` or `custom_tool_call` is a call, and its `*_output` ends it by `call_id`. Current Codex runs commands
  in one `exec` tool, whose input is a JavaScript cell calling `tools.<name>(…)`. A cell that calls one tool is shown as that tool
  (`exec_command` with its command when given as a plain string, `apply_patch` with its files), and a cell of only such commands
  as `exec` with its commands. Any other cell is shown with its code. Nothing in a cell is run.
- `wrongstack.jsonl.v1`: the records `[reply] select` names (`message_appended`), in Claude Code's shape. A message in the person's
  role that holds `tool_result` parts gives those results; WrongStack's notes beside them give nothing. Any other is the person's
  message, by `[reply]`: WrongStack's own notes in the person's role (`origin = "runtime"`) are left out by `person_origin`. The
  agent's are `text`, `thinking` and `tool_use` parts, its tools named in lower case (`bash`, `read`, `edit`, `grep`). The
  rewrites of earlier messages (`message_updated`, `messages_replaced`) and the tool and model events give nothing.

`AgentKind.transcript` says a node serves the Chat view for a kind.

## The tool's own updater (`[update]`, ADR-0166)

For a program the owner installed outside Agora's folder (`yours = true`), the node may run the tool's own updater at the owner's signed
word (Machines → Agents → Update). Older engines ignore the section, and a kind without it offers no self-update.
Codex terminals skip Codex's startup update check on launch, resume and carry on. Updates are available through the
machine's update controls.

```toml
[update]
command = ["wstack", "update"]                 # the updater
check = ["wstack", "update", "--check-only"]   # optional: a run that changes nothing
version = ["wstack", "--version"]              # optional; default: the program and `--version`
version_regex = '(\d+\.\d+\.\d+)'           # optional: the version is its first group (or the whole match); default: the first non-empty line
```

Engine 39 adds two optional check templates, `check_current` and `check_available` (ADR-0181).
Declare both with `check`. Each must contain one `{version}` for the installed version.
Only the second takes one `{latest}` for a newer version. A template is a single literal line
of at most 256 bytes. The entire stdout result must match one template. Versions are three
canonical decimal integers, each fitting in a u32. Unknown output leaves the result unclassified.

Each argv starts with the kind's own program, `[process] launch`'s first word, which must be a bare name (no path). Every other word is
1 to 64 bytes of `A-Z a-z 0-9 . _ = : / @ + -`, not starting with `@` or `+`: no space, quote or shell character, so a Windows `.cmd`
shim is given nothing it could read as a command. At most 8 words per argv; `version_regex` at most 256 bytes and a valid regex. A
manifest that breaks any of these is refused. The node runs the program it resolved itself (never one named by the hub, the window or
a message), only from its own manifests; see `docs/specs/protocol.md`, "Running an agent's own updater from the window". Shipped for
`claude-code`, `codex`, `wrongstack` (with `check`) and `antigravity`, from the subcommands checked on 2026-12-10.

## A host-mode terminal agent (`[host]`, ADR-0190)

A kind whose program can act as a host (it reports its own events on the agent's report socket and takes its wake as an MCP
notification) says so with `[host]` (`min_engine = 42`; an older engine refuses the manifest instead of half-reading it):

```toml
[host]
args = ["--from-agora"]                       # added to the launch command in host mode
probe = ["--version", "--json"]               # run once; its JSON answer says whether this program is a host
version_path = "hostProtocol.version"         # dotted path to the tool's own host protocol version (an integer)
versions_path = "hostProtocol.agoraVersions"  # dotted path to the Agora protocol versions the tool can speak (integers)
features_path = "hostProtocol.features"      # optional, engine 46
min = 1                                       # the lowest protocol version the node will host
# answers = true                              # optional, engine 51: speak version 3, whose approvals Needs you answers
```

`args` and `probe` are 1 to 4 options of 2 to 64 bytes each: each starts with `-` and holds only letters, digits and `-`, so no
word can name a subcommand (`update`, `login`) the unconfined probe would run. The paths are dotted words of
`A-Za-z0-9_`, at most 128 bytes. `min` is at least 1, and no other key is allowed. A manifest that breaks any of these is refused.
With `features_path` the node reads at most 16 strings of at most 32 bytes each. Only the exact word `standby` advertises
wake-as-turn support. Unknown words are ignored. A missing or malformed list supplies no features and does not change host
negotiation or permission to wake a run. The cached answer is specific to the program and host specification.

The node hosts the kind when the probe's list holds a version from `min` up to the highest the node speaks for it: 2, or 3 when
`answers = true` (ADR-0190 Amendment C). Otherwise the kind runs as without the section, with screen rules and the typed wake.
`answers` is an optional boolean (`min_engine = 51`), off when absent; no shipped manifest sets it yet. With it on, a run told
`AGORA_HOST_PROTOCOL=3` may send its approval prompt with the request, and a person answers it from the window
(`docs/specs/mesh-tools.md`, "A host-mode agent"). Host mode is decided by that list alone; the tool's own
version is only shown. `agora doctor` runs the same probe for each such kind it finds (its `host-protocol` line), never for a kind the
registry policy turned off. The probe, the launch and the wake are ADR-0190's; see
`docs/specs/mesh-tools.md`.

## `[mcp]` injection

Placeholders in `path`, `flag` and `env` values: `{worktree}`, `{socket}` (this agent's mesh socket), `{mcp_command}` (the
program serving it, `agora`) and `{config_file}` (the file written for `config_file` and `cli_flag`); an unknown placeholder
is an error. The written JSON is the usual `{"mcpServers": {"agora-mesh": {"command", "args"}}}` with
`args = ["mesh", "stdio", "--socket", <socket>]`. The `agora-mesh` entry never holds a `lazy` key and `[mcp]` cannot name one
(ADR-0190 decision 7): a client that started the server only when its model first used a tool would leave a host's wake unread.

Safety: a manifest is third-party input (threat T6), so files are written **only inside the agent's worktree**: `..` and
absolute paths outside it are refused, no symlink on the path is ever followed (a repository can contain
`.mcp.json -> ~/.ssh/authorized_keys`: a symlinked file is replaced by a real one, a symlinked directory refuses the start), and
the written file is added to the worktree's private `info/exclude` so it stays out of `git status`. Flags and variables are
added at every launch, restarts and resumes included; a resumed agent gets a fresh endpoint. An agent whose manifest has no
`[mcp]` still joins the mesh. A manifest whose injection fails does not start (it asked for something the node refused).
`[mcp]` is for terminal agents: a structured agent (`[adapter]` or `[structured] acp`) needs none, the node passes its mesh server in
`session/start` (`adapter-protocol.md`).

## `[resume]` and `[session]` (ADR-0060)

`[resume] argv` is how a terminal agent continues its own session: `{session_id}` is replaced by the session id the node holds for
the agent. The node uses it after a crash (restart), and after its own restart when someone chooses Resume (`agent.resume`) or the
node's policy resumes by itself.

`[resume] continue_argv` and `[resume] continue` (ADR-0060 Amendment A) say how the node continues an agent that was **working** when the node
stopped, after it brought the agent back **by itself** (never when a person pressed Resume, and not for an agent that was waiting for a
person, idle, finished or unknown): `continue_argv` is the resume command with one more argument, `{continue}`, which stands for the sentence
in `continue` (that the session was cut off by a restart, to check the state of what it was doing first, then carry on); `{session_id}` is
replaced as in `argv`. The sentence is data: one plain line of at most 512 bytes, which does not begin with `-` and holds no `{`, `}` or
control character, and it is given as an argument of its own, never inside a shell string. The two fields go together: one without the
other, a `continue_argv` without `{session_id}`, or one in which `{continue}` is not an argument of its own makes the manifest invalid. A kind
without them is resumed as usual and gets no message. The node's policy line `resume.continue = on | off` (default on) decides, and no
command or message from the hub carries it; the ledger records when the message was sent, so it goes once for each interruption.

A chat kind (`[structured] acp`, no `[process] launch`) has no resume command: its `[resume]` holds only `continue` (`min_engine = 53`; any
other field beside it, or the sentence alone in any other kind, makes the manifest invalid). Under the same rules the node sends it as a
prompt with source `INPUT_SOURCE_MESH` once the agent is back, only when the conversation asked for was loaded (not when the bridge had to
open a new one) and no turn runs. The conversation shows the node's notice (`CHAT_KIND_NOTICE`, code `agent.told_to_carry_on`, no
parameters) in place of a prompt entry. An engine before 53 refuses such a manifest and keeps the one built into it.

`[resume] fresh_argv` (optional) is the command that starts the session from nothing under the id the node holds (`claude --session-id
{session_id}`), for a tool that saves no session until it is first spoken to, so `argv` fails at once for an agent that never was. The node
uses it for one restart after a resume (its own, a person's or a crash restart) that failed within 30 seconds of starting, and then
goes back to `argv`. It needs a program (a plain name, no placeholder) and `{session_id}` in an argument, and takes no `{continue}`; otherwise the manifest is invalid. Only declare it
for a tool that refuses to start a new session over an id that already exists, so a failed resume of a real conversation is never
overwritten. A kind without it is resumed as before.
For a listable kind (`[sessions]`), ADR-0179 limits this to one crash recovery attempt. The node must have
chosen the id for a new launch in this process, and the original process and its first native resume must both
fail within 30 seconds of that launch without terminal input. A selected conversation, a restored agent and
an explicit Resume never qualify. A missing file by itself cannot trigger a fresh start.
For stores with `[sessions] id_filename = true` (engine 37, glob ending in `/*/*.jsonl` with no earlier wildcards),
the node looks for `<session id>.jsonl` in the account's project directories. Only a complete lookup proving absence returns
`agent.session_missing`. On an incomplete lookup the native resume command decides. The owner can still choose a new conversation.

`[resume] fork_args` (optional, `min_engine = 41`, ADR-0118 Amendment D) are arguments the node adds to a native resume, so the
conversation goes on under a new id the node chose (Claude Code: `["--fork-session", "--session-id", "{new_session_id}"]`, checked on
2.1.351). They are appended to `argv`, and in `continue_argv` they go just before the message argument, which stays where the manifest
put it; never to `fresh_argv`. The same holds for a conversation a start picked (ADR-0154). The new id is the agent's session from its
start, and the session ledger keeps the id it was forked from beside it. `{new_session_id}` appears in them exactly once and nowhere
else in `[resume]`; no argument is empty or holds a NUL, another placeholder or another brace. Otherwise the manifest is invalid.
A tool writes no conversation under the new id until it is spoken to. When a lookup as above proves there is none, the next resume or
restart continues the id the session was forked from instead, under another new id; the restarts of one supervision tick look for at
most 50 ms in all and otherwise resume the held id. A forked session is never started from nothing (`fresh_argv`), and a session is
never its own fork. A kind without
`fork_args` continues under whatever id the tool picks, as before.

A conversation the tool moved in place (t-12337) is resumed where it went. Claude Code 2.1.352 forked every running session into a
new file at a login change, without restarting; the new file is named after a new id and its lines still name the launch id as
`session_id`. `claude --resume <launch id>` then loads only the turns before the fork (measured on 2.1.353 with a synthetic pair).
When the usage reader (`[usage.file] session`, above) finds such a file, the node records the move:
- the file is read as the agent's own (its lines name the agent's folder) and is not named after the held id;
- its newest own line (not a copy) names the held id;
- its own id is a UUID that no other agent holds, not even an interrupted one in the session ledger;
- the kind's id is chosen by the node (`[session] id_args`).
The newest such file wins. The move is audited in `session-switches.log` (source `moved`, ids only) and kept in the session ledger.
Every later resume of the held id continues the moved conversation instead, forked under a new id as above: a restart after a crash,
a take-up followed by a restart, the person's Resume and an automatic resume. A conversation the person picks is never replaced. A
move is dropped only once its file is proven gone (the tool pruned it), looked at after each usage read: never because a reader new
after a node restart has not read that older file; the reader lets a removed file go, and the files are looked for every 5 seconds.
Between the pruning and that look, one resume may still name the missing id. A moved id the tool refuses is retried like any failing
resume, up to the restart limit, and never replaced by the launch id: that would lose the turns since the move without a word. The
live run keeps the held id whatever its hooks report; which id Claude Code's hooks send after such a fork is not measured. A
same-user process (an unconfined peer) could plant such a file in the agent's sessions folder and so choose what a later restart of
the agent resumes: the reach it already has by editing the held id's own transcript (T79). A confined agent cannot write there, and
the node never runs or follows the file's content: only its name, as a UUID, goes on the command line.

The node holds a session id only when it learned one:

- **`id_args`** (Claude Code, `--session-id <uuid>`, checked on 2.1.319): the node chooses a random v4 UUID at the agent's first launch,
  adds `id_args` with `{session_id}` replaced, and records the id (`AgentSessionReported`) right after the start. Restarts and
  resumes use `[resume]` instead and never add `id_args`.
- **`[session.file]`** (Codex, which has no flag for it: `~/.codex/sessions/YYYY/MM/DD/rollout-<time>-<id>.jsonl`, whose first line is
  `{"type":"session_meta","payload":{"id":...,"cwd":...}}`, checked on codex-cli 0.167.0 and 0.167.1): while a terminal agent runs
  without a session id, the node looks every 3 s, for at most 30 minutes, at the files the glob matches that were written after the
  agent's process started, and takes the id from the first line (at most 64 KiB) when it passes `select` and its `cwd` is the agent's folder.
  This is per process: a restart or a resume of an agent still without an id runs a new process, which waits (30 minutes, files newer
  than its own start) afresh, also when discovery gave up on the process before. A process's start is the time the node took right
  before spawning it, with no slack, so a restart moments after the earlier process wrote its file never gets that file; a file the
  new process writes within one tick of the file system's clock after its start can be missed. A process taken up from the terminal
  holder keeps that start as the earlier node recorded it in the ledger (`process_since_ms`); only a process whose start the node does
  not know counts files from 2 s before it first saw it. An id found for a process that has been replaced or stopped since is dropped,
  as is one another agent holds by the time it is set, and one found never replaces a session the agent already has (#925).
  It takes one only when exactly one new file fits and no other agent has that id. Two agents in one folder are rivals, and both get
  none (a file cannot say which is whose), when they are of one kind, or of kinds whose globs could match the same files: the fixed
  directory of one glob (before its first `*`, with `{home}` replaced, `.` and `..` resolved) is the other's or holds it, as written or
  with links resolved (a link is followed even before what it points to exists, and a `..` after a link steps out of
  where the link leads, as the filesystem does), compared without case (one folder on Windows and
  macOS; on Linux this only adds rivals). A root that cannot be resolved, for example through more than 40 links, makes its agent a
  rival of every other kind in the folder. They are not rivals when both `select`s ask for different values at the same `path`.
  This is decided from the manifests before any file is read, for every waiting agent at once, so kinds that share a session folder
  lose Resume in that folder rather than risk continuing the wrong conversation. Folders are looked at on disk only for agents that
  could contend (of one kind, or of two kinds whose `select`s are not exclusive), session roots only for two such kinds; two agents that both
  gave up already are not compared again, and each agent's folder and root are looked up again only after 30 s or when the path changed (a manifest reloaded under a running agent
  gives a new root; a workspace moved and its old path made a link is found the same as the new one at the next look). A root that exists is resolved by the OS's own rules; one not
  made yet is walked through its links. The lookups run on a thread of their own, never on the node's supervision thread, so a stalled mount cannot hold up state or approvals;
  until the answer arrives the agents concerned get no session (and are not given up on). An agent for which two files fit gets none
  either. The first line counts without its `\n` or `\r\n`. A session file's id must be a UUID. An agent without an id can only be
  started again in its folder, never resumed. Known limit: this assumes no link inside a wildcard directory of a session glob points
  into another kind's session root (`logs/*/*.jsonl` with `logs/linked` pointing at `store`, against `store/*.jsonl`); such a setup
  can attribute a session to the wrong agent.
- **Every id that goes on a command line** (`[resume]`, `id_args`) must start with a letter or digit and hold only letters, digits,
  `.`, `_` and `-`, at most 128 characters (`agora_node::session_files::argv_safe`), so an id can never be read as an option such as
  `--dangerously-bypass-approvals-and-sandbox`. It is checked where an id is found (session file), reported (a terminal agent's hook),
  read from the ledger, and right before the argv is built. An adapter's own id travels in JSON and may be anything, but one that
  fails the check is not kept in the ledger, so such an agent is offered Start again after a restart. `--` is not put before the id:
  it was not checked against the real `claude --resume` and `codex resume`.
- **Start again** of a kind with `id_args` gives it a new node-chosen id, so it can be resumed after the next restart.
- An adapter or ACP agent reports its own session (`session/reported`); it needs neither.

The table is new in this engine version; older nodes ignore it. When the node itself runs inside a Claude Code session (it inherited
`CLAUDECODE` or `CLAUDE_CODE_CHILD_SESSION`), it leaves `CLAUDECODE` and every `CLAUDE_CODE_*` variable out of the terminal agents it
starts: Claude Code that inherits them takes itself for a child session and saves no transcript, so `--resume` would have nothing to
load. A node started normally passes them on.

## `[sessions]` (ADR-0154)

The start window offers a kind's earlier sessions in the chosen folder; a kind without `[sessions]` offers only a new one. Each session
is one file the glob matches (`*` within one path component), one JSON object per line. The glob starts with `{home}/`, or with
`{config_dir}/` and then `config_dir` (`{home}/...`) says the tool's own folder; when the agent starts in an account of the node's
(ADR-0134) the account's folder replaces it, so no session is listed or resumed across accounts. No `..` and no NUL, in either.

The node reads only the head of each file (64 KiB), newest file first: the first whole line that `select` names (any line when unset)
and that has a string at `id` and at `cwd` names the session and the folder it ran in. Only a session whose `cwd` is the chosen folder
(as written, or the chosen folder with its links resolved; the `cwd` a file records is never resolved) and whose id passes the command
line check below is listed. `id_after` (optional, engine 36, at most 8 bytes) makes the id what follows the last `id_after` in the text
at `id`, for a tool that records a path-like id (WrongStack: `<day>/sess_<id>`, resumed as `sess_<id>`); the command line check judges
the result. `time` (optional) is that
line's RFC 3339 start. With `title = true` (needs `[reply]`), the first message of the person's in the head, by the `[reply]` rules,
is the title, with control characters and runs of white space made one space and cut to 80 characters; a message that then starts with
one of `title_skip` (at most 4, each at most 64 bytes) is text the tool wrote in the person's role, and the next one is looked for.
At most 50 sessions are listed, from at most 1000 files read, in at most 2 s; one row per session id, its newest file. Paths are
dotted keys of letters, digits and `_`, at most 128 bytes. A `[sessions]` needs `[resume] argv` with `{session_id}`.

A picked session starts with `[resume] argv` and the session id, then what a new launch adds for the run (hooks, MCP and skills
flags, status line). With `launch_args = true` the launch options and settings the start window chose follow it as they follow the
launch command; only declare it for a tool checked to take them with its resume command. `[session] id_args` is never added to it.
Older engines ignore the table.

**One JSON document per session** (`format = "document"`, engine 54, ADR-0154 Amendment A). For a chat kind (`[structured] acp`) the
node's own ACP bridge runs, with no `[process] launch` and no `[adapter]`: each file the glob matches (ending in `.json`) is one JSON
object, which may have no final newline. The node reads the first 256 KiB of each and takes the object's own top-level strings named
by `id`, `cwd`, `time` and `title_at` (top-level keys of letters, digits and `_`), in whatever order they come, never a key inside a
nested object or array; it stops at the first of all four found, the key `history`, the end of the object or the 256 KiB. A file
without `id` and `cwd` by then, whose `cwd` is not the chosen folder, or whose name is not `<id>.json`, is left out; a title the head
cuts is not shown and the session is listed with its date. The conversation itself is never read. `select`, `title`, `title_skip`,
`launch_args`, `id_after`, `id_filename` and `append_system_prompt` are refused here, and no `[resume] argv` is needed: the node starts
the bridge as `acp-bridge --strict-resume` (adapter protocol) and gives a picked session as `resumeSessionId`, which the bridge
loads with `session/load` or refuses, never opening a new conversation in its place; so are its restarts. A separate worktree never
takes a picked session. A picked conversation is reserved for its start while the bridge loads it: a second start of it, or the resume
of another agent of the node on it, is refused as in use until that start ends (a load the agent refuses gives it back at once).

## `[sandbox]` (ADR-0047)

`[sandbox] read = ["~/.config/tool"]`, `write = ["~/.cache/tool"]` lists what the agent needs beyond its worktree when the node
confines agents (`~/` is the home folder; relative paths and `..` are ignored). These are requests: the node adds them only for
a kind its owner listed in `sandbox.trust_manifest` in the node's `policy` file, so a community manifest cannot widen anything by
asking.

## `[adapter]` (L3)

`[adapter] command = ["program", "args"...]` (and optional `env`) makes the kind an adapter agent: the node starts the
process in the agent's own worktree, runs `initialize` and `session/start`, and drives the agent through the adapter protocol
(`docs/specs/adapter-protocol.md`) instead of a terminal. The adapter's `state/update` is a reported state (it wins over
anything else); chat items, usage, approval requests and the native session id are passed on as supervisor events; a crash leaves the
agent as `unknown` without touching others. Prompts and verified approval decisions are relayed by the node. Adapter agents have
no terminal, so terminal commands do not apply to them. An adapter that crashes is restarted with the same backoff and budget as a
terminal agent: the agent is `unknown` meanwhile, its session is resumed when the adapter reported one, and each restart is said in its
conversation (notice `adapter.restarting`). Once the budget is spent the agent ends with an error and its conversation says so (notice
`adapter.gave_up`); see `docs/specs/adapter-protocol.md`.

## Login credentials (`[accounts] credential_env`, ADR-0084)

`credential_env` lists the environment variables the agent reads for its login. It does nothing by itself: the owner stores a value on the
node (`agora node secret set NAME`, value from standard input or a no-echo prompt, never an argument; `list` shows names only; `remove NAME`)
and names it for the kind in the node's policy file, `credentials.<kind> = NAME, NAME`. When an agent of that kind starts, the node puts
those names, valued from the store (else from the node's own environment of that name), into the agent's environment. Only names the
manifest declares are passed, only to that kind, and never to helpers of other kinds. Every name any loaded manifest declares is removed
from the environment the node inherited, for every agent whose kind is not listed for it. Shipped for Claude Code
(`CLAUDE_CODE_OAUTH_TOKEN`, `ANTHROPIC_API_KEY`) and Codex (`OPENAI_API_KEY`) only: names not checked on a real version are not declared.
A fault in the field (too many or malformed names, a reserved name) refuses the manifest (`accounts.credential_env`).

## Login on a descriptor (`[accounts] credential_fd_env`, ADR-0162 (b))

`credential_fd_env` (engine 25) maps one name of `credential_env` to the variable the kind reads that login's descriptor number from;
from engine 44 it may map two (t-6741). A start passes one descriptor: when the policy lists both, `credential_fd_first` goes on the
pipe (the login the tool itself takes when it has several, checked on a real release; without it, the first in the kind's own
`credential_env` order, never the order `credentials.<kind>` lists them in) and the other is set nowhere, neither its name nor its variable (`agora doctor` says which,
`credential-one-pipe`), so the tool gets exactly one login.
For a terminal start with no account chosen, where the policy lists the name for the kind and a value exists, the node writes the value
into a pipe and passes its read end as an inherited descriptor (`agora_platform::pass_bytes`): the variable holds the number, which is
no secret, and the name itself is set nowhere in the agent's environment, not even from what the node inherited. The number is
whichever is free, often more than one digit: a shell launch line reads `/dev/fd/$VAR`, as dash (Ubuntu's `/bin/sh`) takes only one
digit in `<&N` (t-5405). That happens where
the start can pass a descriptor (Unix; for an agent the holder starts, a holder of link version 4,
[the holder link](holder-link.md#passing-a-login-adr-0162-b-link-version-4)); elsewhere (Windows, a holder below version 4, a start
with an account) the login goes in the environment as above. A pipe that cannot be made fails the start. A kind an adapter starts
(`[adapter]`, `[structured] acp`) may not declare it: the measured adapter does not pass the descriptor on, so its login stays in the
environment (t-5253). A fault in the field (more than one entry, a key that is not one of `credential_env`, a malformed or reserved
variable, one that is a login name or `config_dir_env`, an engine below 25) refuses the manifest (`accounts.credential_fd_env`). No
shipped manifest declares it until its variable is checked on a real version (ADR-0059).

`[hooks]` (ADR-0118 decision 8): `format` is one of the known writers (`claude_settings_json`); `flag` must hold `{hooks_file}`.
With `format = "codex_config_flags"` (`min_engine = 19`, t-2321) the node writes no file and `flag` is left out: it adds one
`-c` `hooks.<Event>=[{matcher=…, hooks=[{type="command", command=…, timeout=5}]}]` per event name, in the manifest's order, with
the same report command as the file format's (Codex's `-c` overrides, checked on codex-cli 0.172.0 and 0.174.0). The command holds no
socket, token or agent id, so the arguments are the same for every agent of the node: Codex asks the person to review new hooks
("Hooks need review") once per machine, and again only when the node's program path changes (an install moved to another folder).
"Continue without trusting" runs no hook, and the agent keeps to its screen rules. On Windows these hooks are given only with
`windows_shell = "powershell"` (`min_engine = 21`, t-2569, only beside `codex_config_flags`): the tool runs its hooks in PowerShell
when it finds one, so each command is `& '<node program>' agent report …`, every word in single quotes with each quote doubled (the
curly ones too) and the program's path without a `\\?\` prefix. The node gives them only when PowerShell is where Codex 0.174.0 looks
(`pwsh.exe`, then `powershell.exe`, each on `PATH` and then in its standard folder): without one Codex falls back to `cmd.exe`, which
reads neither quoting. The arguments are the same for every agent of the node, as on Unix, and a confined Windows agent still gets
none. Unix ignores the key. A hooks file (`claude_settings_json`) is given on Windows only with `windows_shell = "git_bash"`
(`min_engine = 26`, t-5183, [the check](../reviews/2026-12-09-claude-code-hooks-windows.md)): the tool runs a command hook in Git
Bash, so each command keeps the POSIX quoting, with the program's path written with `/` and without the long-path prefix. The node
writes the file when it finds Git Bash the way it does for the status line, so the manifest also needs `[status_line]
windows_bash_env`. Engine 40 accepts `windows_powershell_min_version` for the native PowerShell fallback (t-6723).
It takes three nonnegative integers for the tool's major, minor and patch version and requires
`format = "claude_settings_json"` and `windows_shell = "git_bash"`. Without Git Bash, the fallback requires a known
PowerShell shell and a verified version of the native executable selected for that launch. The node checks each new
process, including after a restart. Shipped manifests omit the floor and use screen detection when Git Bash is absent.
A confined Windows agent gets no hooks file.
Engine 57 accepts `windows_direct = { product = "…", min_version = [major, minor, patch] }` beside `windows_shell = "git_bash"`
(t-19338): the tool starts a hook's program itself when the hook has `args`, so no shell starts before and after each tool call. The
node reads the product name and the version from the version information in the file of the program a start selected, again for each new
process, and starts nothing for it. When the product is that one and the version is not below the floor, the run gets a second file, in
which the reports of a turn have the program as `command` and its words as `args`. The report of `SessionStart` (the node knows it by
its shell line), the permission prompt's ask and the stand keep the shell line. Any other program (a script, another product, no
version information, an older version), a start with a `PATH` of its own and a confined agent keep the first file.

Following Claude Code's session after `/resume` or `/clear` (ADR-0118 Amendment B) works on Linux and macOS only until
Windows is measured further. The node keeps the current session ID when the reporter is below a shell wrapper.

For each hooks format,
each event's `name` is at most 64 of `A-Za-z0-9_`, `session` at most 64 of `A-Za-z0-9_.` (both go into a shell command), and a
`matcher` at most 64 printable characters (JSON only); `trust_ms` is 1000..=60000 (default 5000); at
most 16 `[[hooks.event]]`, each with `state` one of `working`, `blocked`, `idle`, `done` (never `unknown`); unknown keys refuse the
section (the old `install = "builtin:..."` was never read and is refused now). An event's `mail` (`min_engine = 33`, ADR-0175 decision
1, t-6330) is `context` or `stop`; every entry of one event name says the same, and one event name at most says `stop`. The node reads
it by the event's name when that event's hook reports (`docs/specs/mesh-tools.md`); the hook's command is the same with or without it,
so a tool that reviews hooks by their text (Codex) is not asked again. `stand` with `stand_max_s` (`min_engine = 34`, ADR-0175
decision 1, t-6331; both or neither, 60..=1800, and an event whose `mail` is `stop`) makes the run stand by at the end of its turn for
its next direct item (`docs/specs/mesh-tools.md`): `async_rewake` (`claude_settings_json` only) adds a second entry to that event,
`{"type":"command","command":"<agora> agent report --event Stop --session-from <session> --stand <stand_max_s>","timeout":<stand_max_s>,
"async":true,"asyncRewake":true}`, which runs in the background and exits 2 with the node's fixed line on an item (the tool wakes the
agent with it); `blocking_stop` (`codex_config_flags` only) adds `--stand <stand_max_s>` to that event's own report and sets its
`timeout` to it, so the tool holds the turn until the node answers. Every other entry stays the same. An event's `ask` (`min_engine = 49`,
ADR-0200 layer 1, t-12291; `claude_settings_json` only: Codex's dialog is hidden while its hook waits) is `permission` or `end`; every
entry of one event name says the same; one event at most says `permission`, with no `matcher` (every permission prompt of the tool),
and `ask_max_s` (30..=600) is given exactly when one does. The node writes that `permission` event's entry as
`{"type":"command","command":"<agora> agent ask --hook <binding> --event <name> [--session-from <session>]","timeout":<ask_max_s + 10>}`
in place of its report (the command reports `blocked` itself first), every word quoted as the report's are for the same shell; the
binding is minted for each launch, and when it cannot be made the entry stays the report and the tool's own dialog decides. Every other
entry, the same event's included, stays the same, in its order. The node reads `end` by the event's name when that event's hook reports,
and ends the run's open prompt then. An event's `call` (`min_engine = 55`, ADR-0161 Amendment B, t-15492) is `start` (before a tool
call) or `end` (after it), only with `state = "working"` and `[hooks] tool`; every entry of one event name says the same. The two paths
reach the hook's command in the run's environment (`docs/specs/mesh-tools.md`), so the command stays the same. The Claude Code manifest sets it (engine 49): `PermissionRequest` asks, `PostToolUse` and `Stop`
end, `ask_max_s = 600`; no other shipped manifest does (Codex's dialog is hidden while its hook waits).
