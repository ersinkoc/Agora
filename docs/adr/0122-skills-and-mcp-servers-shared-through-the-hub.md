# 0122. Skills and MCP servers shared through the hub
Status: Accepted (Amendments B and C: Accepted 2026-12-05)
Date: 2026-11-27
Amended: Amendment A (Accepted 2026-11-27, the maintainer's answer "Accept"): the node's launcher gives a shared MCP server its secrets.
Amendment B (Codex loads shared skills from a folder of the node's in its plugin cache): Proposed 2026-12-04, below; not to be built until accepted.
Amendment C (a kind that takes one MCP file gets the mesh server and the shared servers in one file outside the worktree): Accepted
2026-12-05, built (t-2318), below.

Accepted: 2026-11-27 (the maintainer's answer to the question listing the written decisions). The open questions' proposed answers stand.
Decided later the same day (the maintainer): the additive `ShareItemSigned.name` (7), for a removal that carries no item, is covered
by this ADR's schema approval; a node's `share.mcp_urls` defaults to `allow` (a URL server is one the owner signed and published,
and a machine that must not send its code out says `forbid`), and the window warns when the owner publishes one that agents may send
repository content to that address.

Origin: the maintainer's orchestration request of 2026-11-27 ("skills and MCP servers shared through the hub"), roadmap M8.4.

## Context

- **What exists.** Each node gives each agent it starts one MCP server, the mesh (`agora-mesh`), through the method its manifest
  declares (`[mcp]`: a JSON file passed with a flag for Claude Code and WrongStack, `-c mcp_servers.…` overrides for Codex;
  `crates/agora-adapters/src/inject.rs`). Any other MCP server, and any skill, is set up by hand in each tool's own configuration
  on each machine. With many machines and kinds, they drift apart: one machine's agents have the database server, another's not.
- **Invariants that bind this.** The hub cannot widen node policy; a sensitive action needs a person's signature verified on the node
  (ADR-0020). Secrets never leave the node (ADR-0084). Agents are data: a new kind's support is a manifest, not core code. An MCP
  server with a command runs a program on the node, so delivering one is a sensitive action.
- **What a skill is here.** A folder of instructions (a `SKILL.md` and a few text files) an agent loads when it judges it useful. It
  carries no program of its own, but it steers the agent, so it is the owner's instruction, never another agent's.

## Decision

1. **Two kinds of shared item, both plain data.**
   - **An MCP server definition**: a name; either a program (`command`, `args`, `env`) or a remote server (`url`, `headers`). Values
     that are secrets are written as references, `{secret:NAME}`, never as values.
   - **A skill**: a name, a short description, and its files (UTF-8 text only, at most 64 files and 1 MiB in all, paths inside the
     skill's folder, no links).

   Each item has a content hash; a change is a new version of the same name.
2. **The owner publishes, and signs.** In a team (ADR-0049) only the owner publishes, changes or removes an item; a solo hub's
   person is the owner. Publishing from the window signs `(item hash, scope)` with the publishing device's key, over a new signing
   domain `agora-share-item-v1` with shared vectors, as approvals are signed. The hub stores the item, its signature and its scope,
   and serves them; it cannot make one up or widen one, because a node checks the signature against its own trusted devices.
3. **Scope.** All projects, or one project; optionally only some kinds. An agent gets the items whose scope covers its project and
   kind, at its start.
4. **The node decides.** Node policy `share.items` (`on` by default, since every item carries the owner's signature) or `off`;
   `share.mcp_commands`, when set, is the list of programs an MCP server item may run on this node (anything else is refused on
   that node and shown so). A node that refuses an item says why in its answer to the hub, and the window shows it on the item.
5. **Installed per agent, at its launch, never into the person's own configuration.** The node adds the items to what it already
   writes for the mesh server, through the manifest:
   - `[mcp]` gains `server_flag` (the flags for one more server, repeated per server, for kinds like Codex that take flags) and the
     JSON file simply gets more entries;
   - a new `[skills]` section declares how a kind loads a folder of skills (a flag naming a folder the node writes under its own
     data folder, outside the worktree). A kind is given skills only once that way was checked on a real version of it (ADR-0059's
     rule); until then the window says "this kind does not take shared skills".
   An item never lands in `~/.claude`, `~/.codex` or a repository, so removing it is removing it from the next launch.
6. **Secrets stay on the node.** `{secret:NAME}` is filled from the node's secret store (ADR-0084) when the agent starts. A server
   whose secret is missing on a node is not given to that node's agents, and the window says which secret, on which machine.
7. **When it takes effect.** At the next start or resume of each agent; a running agent keeps what it started with. The agent's
   details list the items and versions it was started with, so "which agents still run the old one" has an answer.
8. **Schema (needs the maintainer's OK).** Hub commands `ShareItemPublish`, `ShareItemList` and `ShareItemRemove` (owner only);
   an event `ShareItemChanged`; the node fetches an item's content by hash over its link (`ShareItemGet`) and reports what it
   refused; capability `share.items`; the agent snapshot gains the items it was started with. Append-only, as always.

## Consequences

- One place to add the database MCP server or a team's review skill, and every agent on every machine has it at its next start.
- Nothing is written into the tools' own configuration, so a machine's hand-made setup is never touched or overwritten.
- A node owner keeps the last word (`share.items`, `share.mcp_commands`), and the hub alone can do nothing: a stolen hub can serve
  only items the owner signed.
- Kinds without a checked way to load skills get MCP servers only, until their manifest says how.
- Cost: a new signing domain, a manifest extension, five schema additions, and a section in the window (Settings → Shared).

## Alternatives considered

- **Write into each tool's own configuration files** (`~/.claude/settings.json`, `~/.codex/config.toml`): reaches agents started
  outside Agora too, but edits files the person owns, differs per tool version, and removal would need undoing edits. Rejected.
- **A node-side card for every item on every machine**: safest, but with ten machines one change means ten answers; the owner's
  signature at publishing gives the same guarantee once (decision 2), and `share.items = off` keeps a per-machine veto.
- **Members publish too**: more convenient in a team, but a skill steers every agent and an MCP server runs a program; kept to the
  owner (open question 1).

## Open questions (with proposed answers)

1. Should members publish? Proposed: no, owner only, as for fleet-wide settings (ADR-0112).
2. Default of `share.items`? Proposed: `on`, because every item is owner-signed; the person can turn it off per machine.
3. Remote (URL) MCP servers in the first step? Proposed: yes; they run nothing on the node, only their headers need secrets.
4. Limits? Proposed: 64 items per hub, 64 files and 1 MiB per skill, 32 servers given to one agent.

## Build order (once accepted)

1. Schema, signing domain and vectors (node, web, terminal client), golden fixtures.
2. The hub: store, list, remove, serve by hash; owner-only; audit rows.
3. The node: fetch, verify, policy, secret filling, per-launch injection for MCP servers (Claude Code, Codex, WrongStack manifests).
4. The window: Settings → Shared, publish and sign, per-machine refusals, the agent's started-with list.
5. Skills: the `[skills]` manifest section per kind once checked on a real version.

## Amendment A (Accepted, 2026-11-27): the node's launcher gives a shared server its secrets

Decision 6 says a `{secret:NAME}` is filled on the node "when the agent starts", but the agent's tool reads its MCP servers from a file
the agent can read (`<data>/shared-items/agents/<agent>.json`), so a filled value would sit in that file. Step 3b therefore gives no
server that names a secret (`share.refused`, `secret_needs_launcher`). This amendment says how such a server is given.

**What can and cannot be kept from an agent.** A server started for an agent runs as the agent's user; that user can read the
server's environment (`/proc/<pid>/environ` on Linux) and its memory. So no design keeps a secret from an agent that is set on finding
it. What a launcher can promise is narrower and still worth it: the secret is never written to a file (the agent's config, the
worktree, a log, the hub), never on a command line, and only reaches a process the owner's signed item names, on a machine whose own
policy lets that secret go to shared servers.

1. **The file names the launcher, not the secret.** A program server that names a secret is written to the agent's MCP file as
   `command = <the node's own binary>`, `args = ["mcp-launch", <item name>, <launch id>]`, and no environment. The launch id is 32
   random bytes, made for this agent at its start, for this item only.
2. **The launcher asks the node over the agent's own mesh endpoint** (the socket the node already serves per agent, ADR-0031), with
   a new request `shared.launch {item, launch_id}`. The node answers only for a launch id it made for this agent and item, once
   (single use), while the agent runs, and fills the item's environment from its secret store (ADR-0084). The launcher then replaces
   itself with the item's program (`exec`), so the secret lives only in that process's environment.
3. **The machine decides which secrets may go.** A new node policy key `share.secrets`: the secret names a shared server may receive
   on this machine (default: none). A name not listed keeps the item refused (`share.refused`, `secret_not_allowed`), whatever the
   owner signed: the hub cannot widen it.
4. **Remote (URL) servers with secret headers stay refused** in this step: the agent's tool connects to them itself and reads the
   headers from the file. A later step can make the launcher a local stdio-to-HTTP bridge that adds the headers.
5. **Single use and what it costs.** The agent's tool starts its servers when it starts, so the launcher spends the id first. An agent
   that reads the file and spends the id before its tool does gets the secret (as it could from the server's environment) and the
   server then fails to start, which shows. A restart of the agent makes new ids.
6. **Audit and words.** The node records `share.launch` (the item, the agent, the outcome; never the value). The window's Shared
   section says "needs the secret NAME on MACHINE" and "MACHINE does not let NAME go to shared servers" instead of "not given yet".

Built (2026-11-27): `share.secrets` in node policy; `SharedItems::servers_for` gives such a program as `agora mcp-launch --socket <agent's
mesh socket> <item> <launch id>` (32 random bytes, single use, spent when the agent ends) or refuses it (`secret_not_allowed`,
`share.secret_missing`); the node answers `agora/shared_launch` on the agent's own socket before the broker (`mesh_server.rs`
`launch_reply`, never a tool), filling the environment from its store at that moment; `crates/agora/src/mcplaunch.rs` runs the program
with the agent tool's standard input and output. The window's Shared section says each refusal in words. Review of b9dfb5fe: a launch id also names the item's version, project and kind, so a version the owner changed or a scope narrowed
since the agent's launch gets nothing (`unknown_item`); only the id in the agent's current file is live; an item whose environment
sets a loader's or an interpreter's variable (`LD_PRELOAD`, `DYLD_*`, `NODE_OPTIONS`, `PYTHONPATH`, `PATH`, ...) is refused on every
machine (`env_not_allowed`: it would make an allowed program run anything). **Single use had a cost**, which ADR-0133 removed (2026-11-27): the id now lasts the agent's run with one server at a time; a node restart
stops a held agent's secret servers, which come back when the agent restarts. The URL bridge is built (ADR-0133 decision 4). The `share.launch` record is `<data>/shared-items/launch.log` (owner only): one line per ask with the time, the item, the agent and the outcome (`ok` or the refusal), never the launch id or a value; past 256 KiB it starts again, the one before kept as `launch.log.1`.

Accepted with the proposed answers. Open questions (with proposed answers): (1) `share.secrets` empty by default, so every machine opts in by name: yes. (2) URL servers
with secret headers in this step: no, a later step. (3) A new mesh request needs the schema's approval (`shared.launch` is a node-local
mesh tool, not a hub message): proposed as a mesh tool name only, no schema change; confirm.

## Status of the build

1. Schema: done (2026-11-27). `schema/agora/v1/share.proto` (commands 127..130, results 43..44, events 92..93,
   `AgentStarted.shared_items` 36, `AgentSnapshot.shared_items` 53), capability `share.items` (offered by no one; node and hub refuse
   the commands), error codes `share.refused`, `share.secret_missing`, `share.unknown`, the `agora-share-item-v1` vectors with their
   test, golden fixtures, `protocol.md` "Shared skills and MCP servers" and threat-model row T75. The signed word carries
   `issued_ms`, and a removal is signed too, so an old signature cannot bring back what a newer word replaced or removed.
2. The hub: done (2026-11-27). `crates/agora-hub/src/shares.rs` (store migration 20: `shared_items`, the newest signed word per
   name with removals kept, and `shared_item_refusals`); the byte layouts and the item rules are one module for hub and node
   (`agora_protocol::share`, checked against the vectors). `ShareItemPublish`/`ShareItemRemove`/`ShareItemList` are the owner's alone
   (a member's or viewer's is refused before anything is kept, audited as `share_item.publish`/`share_item.remove`); the hub checks the
   word as a node will (one of the owner's unrevoked devices signed it, the content's hash, the item's and the scope's rules, `issued_ms`
   newer than the word it replaces and at most 5 minutes ahead, at most 64 live items) and writes `ShareItemChanged`. A node asks
   `ShareItemGet` on its own connection once both agreed on `share.items` (the hub offers it now; no node yet); a client never can.
   A node's `ShareItemRefused` about itself is kept against the item's current version. `ShareItemSigned.name` (7) was added for a
   removal, which carries no item. A removal is kept even for a name never published (the owner can retire a name ahead, and a
   captured older publish of it never comes back), the newest 256 removals at most. Tests: `shares.rs` units (the solo owner `owner`
   and a team owner's own id each publish only with their own devices), `dispatch.rs`, store migration, `tests/devices.rs` over a
   real socket.
3. The node: in part (2026-11-27), step 3a done: `crates/agora-node/src/shared_items.rs`. The node asks its hub for the list (names,
   versions and scopes, no content; `ShareItemList` on its own connection) when the link is set, every 60 s, and 5 s after an unanswered
   ask; fetches a changed version with `ShareItemGet`; judges each word with its own trust (`NodeApprovals::remote_grant_term`: a
   device this node trusts, in its term, not limited to projects), the content hash, the rules, the newest `issued_ms` it ever saw for
   the name (kept in `<data>/shared-items/newest`, so a replay is refused after a restart too) and its policy (`share.items = on|off`,
   default on, anything else off and a line not understood; `share.mcp_commands = a, b`, the only programs a shared MCP server may run
   here; `share.mcp_urls = allow|forbid`, default allow, anything but `allow` forbids: a URL server runs nothing here but is a
   channel for the repository's content and for untrusted text into the agent). The items in use are judged again at every poll, so
   a signer untrusted or limited here stops counting within 60 s (`signer_untrusted`). A word it cannot trust changes nothing it uses; only the owner's newer, trusted word its policy will not run ends the version
   in use. A name the hub stops listing is dropped (the hub can only narrow). Each refusal is said once per version
   (`ShareItemRefused`), and the node offers `share.items` while its policy gives items. End to end: `crates/agora/tests/hub_dial.rs`
   `a_machine_uses_only_the_shared_items_a_device_it_trusts_signed`. Step 3b done too: at each launch the supervisor asks for the
   servers in the agent's scope (`SharedItems::servers_for`, judged again first), writes them to
   `<data>/shared-items/agents/<agent>.json` (outside the worktree, readable by this user only; a confined agent may read it) and adds
   the manifest's `[mcp] shared_flag` (engine 7; Claude Code: a second `--mcp-config`, checked with `claude --help` on 2.1.332).
   `AgentStarted.shared_items` names what it got; the file goes when the agent ends, gives up or is stopped. A restart after a crash
   reuses the first launch's arguments, so before it the node takes out of the file, the skills folder and that list every item a
   launch now would not give as that version (removed, replaced, out of scope, untrusted, sharing off) and adds none
   (`SharedItems::prune_for_restart`, test `a_restart_loses_the_items_revoked_since_its_launch_and_gains_none`); for a run taken up
   from the holder with no record of that list (its ledger entry gone) it takes out every server and skill that is not a version in
   scope: a plain server whose entry is not what its version in use writes, a launcher entry whose version in use names no secret,
   a skill whose files are not a version in scope (tests `a_restart_of_a_run_taken_up_without_its_list_loses_the_items_gone_since`,
   `a_restart_of_a_run_taken_up_without_its_list_keeps_no_older_version`, t-576). A kind without
   `shared_flag` gets no shared server, unless it takes servers as flags: `[mcp] server_flag` and `server_url_flag` (decision 5,
   engine 11, 2026-12-01) give each server as flags, made from the servers' file, which stays the node's own record (not given to the
   agent) and from which the flags are made again before a restart, so a revoked item never comes back through the first launch's
   arguments. Codex gets them as `-c mcp_servers.NAME.…` overrides (checked on codex-cli 0.172.0 with `codex mcp get NAME --json`). A
   secret never reaches a command line: a server that names one is given as the launcher (or bridge), whose arguments name the item
   and a launch id only. The same test then starts an agent and checks its arguments, the file,
   its mode and its removal. **Secrets are not given yet** (agora-ac's review of afafe8f3): a secret must never sit in a file the
   agent can read, because whatever an agent reads may go to its model's provider. A server that names `{secret:NAME}` (in its
   environment or headers) is left out and said once (`share.refused`, `secret_needs_launcher`) until a node launcher puts the secret
   only into the server's own environment (and, for a URL server, a small bridge adds the headers), so the file holds names only;
   `{secret:}` in a server's arguments is refused by the rules (a command line is readable by every user of the machine). Even then
   a same-user agent could read its child's environment, the residual ADR-0084 already accepts. **The node is the authority, the hub only the first gate**: before it uses any item (a shared MCP server
   is a program it would start in agents), the node verifies the signed word itself against its own trusted devices (ADR-0061, not
   the hub's list), the content hash and the rules in `agora_protocol::share`, keeps the newest `issued_ms` per name itself, and
   applies `share.items` and `share.mcp_commands` (the hub cannot widen node policy).
4. The window: in part (2026-11-27), MCP servers. Settings → **Shared with agents** (`apps/web/src/components/SharedSettings.tsx`,
   `#/device/shared`, owner only) lists what the hub keeps, with each machine's refusal in words (`secret_needs_launcher` as "needs a
   secret: not given to agents yet"), and publishes, changes and removes a server, each word signed by this device
   (`apps/web/src/net/share.ts`, the shared vectors; a change is signed after the word it replaces). The form keeps secrets off the
   command line, warns that an agent may send what it reads to an address, and says that a server naming a secret is not given to
   agents yet. Skills in the form: built (2026-11-27). "A skill" beside a program and an address takes when to use it (the description) and the instructions; the window writes them as the skill's `SKILL.md` in the open skill format (a header with the name and the quoted description, then the instructions), keeps the skill's other files as they were on a change, and refuses an empty, too long or hidden character before signing; the form says only Claude Code agents load skills yet. Not built: a scope of some kinds only, and adding files beside `SKILL.md` from the window. The agent's started-with list is built: the hub keeps `AgentStarted.shared_items` (at most 32) in `AgentSnapshot.shared_items`, replaced by the agent's next start, and the agent's pane says "2 shared" with the names in its tooltip (`SharedChip`).
5. Skills per kind: the node's part done (2026-11-27). A manifest's `[skills]` section (`layout`, `flag` with `{skills_dir}`; older engines ignore it) says how a kind loads a folder; Claude Code's is `layout = "claude_plugin"`, `flag = ["--plugin-dir", "{skills_dir}"]`, checked on 2.1.332 (`--plugin-dir` loads a plugin folder for the session; `claude plugin validate` on the folder the node writes reports `skills: shared:<name>`; the plugin is now named `shared-with-agents`, so its skills are `shared-with-agents:<name>`, after the window's "Shared with agents", since a bare `shared` could clash with a person's own plugin). At each launch the node judges the skills in the agent's scope again (`SharedItems::skills_for`), writes them to `<data>/shared-items/skills/<agent>/` (`.claude-plugin/plugin.json` naming the plugin `shared-with-agents`, then `skills/<name>/<files>`, each name and path checked again, every file readable by this user only; a confined agent may read the folder), appends the flag only when it got one, names them in `AgentStarted.shared_items` beside its servers, and removes the folder when the agent ends, gives up, is stopped or its start fails (an agent that exits to be restarted keeps it, since the restart's arguments name it). Review of 5c7c1410: a skill is given only when its `SKILL.md` starts with a header whose keys are only `name` and `description`; any other key (the tools allowed without asking, commands to run) is refused (`share.refused`, `skill_header`) so a signed skill cannot go past the machine's own policy; a folder that cannot be written gives no skill and is said (`skill_not_written`) instead of stopping the agent's start (`crates/agora/tests/hub_dial.rs` `a_machine_uses_only_the_shared_items_a_device_it_trusts_signed`). Implementation note (2026-12-04, M8.4): built for adapter kinds too, first opencode (`opencode-acp`, started through `agora acp-bridge`). An adapter kind has no command line of its own, so its `[skills]` names a variable instead of `flag` (`env`, engine 17), one of a closed list in `agora-adapters` (`SKILLS_ENV`), each with its layout: `OPENCODE_CONFIG_DIR` with `layout = "skills_folder"` (`skills/<name>/<files>`, no plugin file). opencode-ai 1.19.6 (probed offline on 2026-12-04) reads that folder as one more configuration folder and adds its `skills/<name>/SKILL.md` to the skills of its other sources, so the person's own skills stay in use; it also reads an `opencode.json` and agent, command and plugin folders there, which the node never writes. A manifest that sets the variable itself, or names one the node passes or sets for an adapter, is refused at load. One path for every adapter launch (`Supervisor::adapter_skills`): a start and a resume give the skills anew; a restart (after a crash, or after a take-up from the holder) keeps what was given. Before every restart, terminal and adapter kinds alike, the skills folder is written again with only the skills still given (`SharedItems::prune_for_restart`; for a run taken up without its start's list, only the skills whose files on disk are a version in scope), so nothing put in it since is read. A confined agent may only read the folder (it lies in the node's data folder; the read is checked with the other grants). Tests: `shared_items.rs` `an_opencode_skills_folder_holds_only_the_skills_given_before_every_launch`, `crates/agora-node/tests/adapter_shared_skills.rs`, `crates/agora-adapters/tests/acp_bridge_env.rs`. Then WrongStack (t-2398, 2026-12-08): its terminal kind (`wrongstack`) takes `layout = "skills_folder"` through its flag, `--skills-dir {skills_dir}/skills`. Probed offline with WrongStack 1.8.3 (`skills list --json` in a scratch home): it reads `<folder>/<name>/SKILL.md` and lists each as `source: "extra"`. A person's own `WRONGSTACK_SKILLS_DIRS` stays in use beside it, and WrongStack passes the list on to the agents it starts, so the node sets no variable. Test: `crates/agora-node/tests/wrongstack_skills_dir.rs`. Its structured kind (`wrongstack-acp`) takes them through `WRONGSTACK_SKILLS_DIRS` (t-4539, engine 24): each variable of `SKILLS_ENV` now says what it names below the node's folder, the folder itself for `OPENCODE_CONFIG_DIR` and `skills/` for WrongStack's, which reads `<value>/<name>/SKILL.md` as extra skills (probed offline with 1.8.3: the folder above lists none). Test: `crates/agora-node/tests/adapter_shared_skills.rs` (`a_wrongstack_adapter_agent_gets_its_skills_folder_below_the_nodes_folder`). Left: other kinds, once their way is checked on a real version (Codex: Amendment B).

## Amendment B (Accepted 2026-12-05, proposed 2026-12-04, M8.4): Codex loads shared skills from a folder of the node's in its plugin cache

Accepted (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a)). Origin: roadmap M8.4 "skills for other kinds"; agent-113's assignment and design review (2026-12-04).

**Context.** Decision 5 gives a kind skills only through a way checked on a real version, and says an item never lands in `~/.codex`.
For Codex every such way was checked on blackview on 2026-12-04 (codex-cli 0.174.0, and 0.172.0 where it says so; a scratch
`CODEX_HOME` and `HOME`, no login, no account):

- **No flag.** `codex --help` names no skills root or plugin folder. `-c skills.config=[{path=...,enabled=true}]` only turns found
  skills on or off; it adds none from elsewhere.
- **The app-server's extra root works but has no place in Agora.** `skills/extraRoots/set {extraRoots}` lists a folder's skills (scope
  `user`), and `[]` takes them out; it is kept in the process only (a fresh process lists nothing, no file holds the path). It is in the
  default schema of 0.172.0 and 0.174.0 (`codex app-server generate-json-schema` without `--experimental`) and works with
  `initialize.capabilities = {}`, while a gated method (`collaborationMode/list`) answers "requires experimentalApi capability". The
  "experimental API" t-829 noted (roadmap M8.4, 2026-12-03) is the label on the whole `codex app-server` command, not on this method.
  But Agora runs Codex in a terminal and has no app-server Codex (the registry's `codex-acp` entry is not installable and untested), so
  the call has no place to be made. A terminal UI pointed at a private app-server (`--remote unix://`) was rejected: the socket would let
  any process of the same user drive the agent, approval answers included.
- **The plugin cache works per launch.** With a plugin folder at `$CODEX_HOME/plugins/cache/<marketplace>/<plugin>/<version>/`
  (`.codex-plugin/plugin.json` and `skills/<name>/SKILL.md`), the launch flag `-c 'plugins={"<plugin>@<marketplace>"={enabled=true}}'`
  alone makes its skills listed as `<plugin>:<name>`: no `config.toml` entry and no marketplace are needed. Without the flag, the cached
  plugin is not listed, so the person's other Codex sessions do not load it. A folder anywhere else loads nothing. Only the inline-table
  form works; `-c plugins."x@y".enabled=true` silently does nothing.
- **Names.** A plain skill in an extra root and one of the same name in `~/.codex/skills` are both listed, with the same name and scope;
  a plugin's skills are namespaced by the plugin.
- **The flag reaches the agent.** Any `-c` makes the terminal UI run embedded, never through Codex's shared background server ("command-line
  configuration overrides ... requires embedded mode", 0.172.0 and 0.174.0), so a per-launch flag is honoured.

**Decision.**

1. **The exception to decision 5.** A kind whose only loader is its own cache gets a folder the node writes there and removes itself,
   enabled only by that agent's own launch flag. Nothing else in the tool's home is written or changed (no `config.toml`, no marketplace,
   no other plugin), and nothing in the repository. For Codex the folder is
   `$CODEX_HOME/plugins/cache/agora-shared/shared-with-agents-<agent>/<version>/` (`CODEX_HOME` as the agent's process sees it, else
   `~/.codex`), with `<version>` a short hash of the skills in it.
2. **The node writes the plugin manifest itself.** `.codex-plugin/plugin.json` holds only `name`, `version`, `description` and
   `"skills": "./skills/"`, never anything from an item, so a signed item cannot add apps, MCP servers, hooks or commands through it.
   The skills follow under `skills/<name>/`, judged as today (`SharedItems::skills_for`: the signature against this node's trusted
   devices, the content hash, the rules, the newest `issued_ms`, `share.items`, the scope).
3. **One plugin per agent.** `shared-with-agents-<agent>`, so two agents with different scopes never share a folder, and the skills an
   agent sees are named `shared-with-agents-<agent>:<name>`. A clash with the person's own skills cannot happen.
4. **Files Codex reads as policy are not given.** A skill's files are allowed by name: `SKILL.md` and plain resource files. Any file
   Codex reads as a skill's metadata or policy (`SKILL.json`, whose `interface` and `dependencies` the app-server schema shows, and any
   other such file the build's probe finds) is refused for the whole skill, with the new code `skill_policy_file`, next to
   `skill_header`.
5. **A probe per Codex version.** The manifest says how (`[skills] layout = "codex_plugin_cache"`,
   `flag = ["-c", "plugins={\"{plugin_id}\"={enabled=true}}"]`, a new engine number so an older engine refuses it). The first time a
   node sees a Codex version (`codex --version`), it checks the layout offline: a scratch `CODEX_HOME` holding a test plugin only, no
   login, `codex app-server` with `initialize` and then `skills/list` with the flag. It keeps the result per version. A version whose
   probe fails gives no skill (`skills_not_loaded`), and the agent starts as usual. The version number alone is never trusted.
6. **Cleanup.** The folder is removed when the agent ends, gives up, is stopped or its start fails (an agent that exits to be restarted
   keeps it, as today's skills folder). At start, the node removes every folder under `agora-shared/` that belongs to no agent it runs or
   holds. A restart prunes as `SharedItems::prune_for_restart` does.
7. **Why a skill was not given, per agent (schema, needs the maintainer's OK).** `SharedItemRef` gains `not_given_code` (field 3, a
   string, empty when given). An agent's started-with list then names the skills in its scope that it did not get, with the reason
   (`skills_not_loaded`, `skill_policy_file`, `kind_takes_no_skills`, ...), and the window says it in words. Additive; an older window
   shows these as given, so the node sends them only to a hub that offers `share.items.not_given`.

**Consequences.** Codex agents get the owner's skills at their next start, the same items Claude Code agents get, named apart from the
person's own. The cost is a folder of ours inside the tool's own home, which the person may see in `~/.codex/plugins/cache`. The node
removes it, and Codex never enables it without that agent's flag. Two points are checked in the build before anything is given: Codex's
own plugin management (`plugin/reconcile`, startup sync, `codex plugin remove`) must leave an unknown cache entry alone, and a session in
the terminal UI must list the plugin's skills. A real session invoking a shared skill stays a person's check.

**Alternatives.** The app-server's extra root, through a future structured Codex (an L3 adapter owning `codex app-server --stdio`):
cleaner, since nothing lands in the tool's home and there is no socket, but it needs a whole Codex integration first. A terminal UI on a
private app-server: rejected (above). Writing `config.toml` or `~/.codex/skills`: rejected by decision 5's own reasons.

Tests: `agora-fake-agent` only, never a real account. A fake Codex that loads a plugin from its `CODEX_HOME` cache when given the flag,
or ignores it (the probe fails). Node tests for the layout, the generated `plugin.json`, the refusal of a policy file, the started-with
list with and without a reason, removal at each end, cleanup at start and pruning at restart.

**Build status.**
- Checked on macOS (2026-12-05, codex-cli 0.174.0, a scratch `CODEX_HOME` and `HOME`, no login), as on blackview: with the flag,
  app-server `skills/list` names `shared-with-agents-agent-1:hello` (`pluginId` `shared-with-agents-agent-1@agora-shared`, scope
  `user`); without it, nothing; the dotted `-c` form does nothing. Four app-server starts left the cache entry alone and wrote no
  `config.toml`. `plugin.json` needs only `name` (`version` and `skills` are written anyway); the skills take the namespace of its
  `name`, so the node writes the folder's own name there. The binary reads a skill's `agents/openai.yaml` (no `SKILL.json` is named).
- Slice 1 (t-2316, inert): engine 20 `[skills] layout = "codex_plugin_cache"` with `{plugin_id}` in `flag`
  (`agora_adapters::inject::plugin_args`, which replaces only that placeholder and takes only an id of `a-z0-9-_.` with one `@`);
  `shared_items::write_skills` writes the plugin's folder with one `<version>/` below it (the first 16 hex digits of a SHA-256 over
  the skills' names, paths and contents), whose `.codex-plugin/plugin.json` holds the folder's name and that hash alone;
  `shared_items::skill_policy_ok` refuses a skill with `agents/…`, `SKILL.json` or a dot-file for this layout (`skill_policy_file`,
  compared without case). No shipped manifest uses it yet.
- Slice 2 (t-2316, inert): the folder is in the Codex home, `CODEX_HOME` of the node (whose environment the agent inherits) when it is
  an absolute path, `~/.codex` when it is unset or empty (`shared_items::codex_home`); a relative `CODEX_HOME`, or no home at all,
  gives a Codex agent no skill (`skill_not_written`).
  `SharedItems::skills_dir_for` names `<home>/plugins/cache/agora-shared/shared-with-agents-<agent>`; the launch flag, and the one
  of a restart taken up from the holder, is `plugin_args` with `shared-with-agents-<agent>@agora-shared`
  (`shared_items::skills_flag`), never a path. Each folder is recorded in the node's own `shared-items/codex-plugins.json` before it is
  written; the folder goes when the agent ends, gives up, is stopped or its start fails, and at the node's start every recorded folder
  of an agent it no longer has is removed (`SharedItems::sweep_codex_plugins`). A restart writes the plugin again with only the skills
  still given (`prune_for_restart`, reading a run taken up without its list from the plugin's one version folder). Known limit
  (agent-191's decision (a), 2026-12-05): two nodes of one user on one machine share `~/.codex`, and the plugin is named by the agent's
  id alone, so agents of the same id on both would write the same folder; the record keeps each node's sweep off the other's folders,
  and test nodes use a scratch `CODEX_HOME`. Residual (agora-ac's review): the plugin goes into the node's Codex home, so an agent
  whose own environment points Codex elsewhere would not see it; `codex.toml` sets no `CODEX_HOME` and names no `[accounts]
  config_dir_env`, and whoever adds either must make `SharedItems::skills_dir_for` use that agent's home. Tests: `shared_items.rs`
  `a_codex_agents_skills_live_in_its_own_plugin_in_the_codex_home_until_it_ends`, `a_codex_plugin_is_pruned_before_a_restart`,
  `the_codex_home_is_codex_home_or_the_users_dot_codex`.
- Slice 3 (t-2316, inert): the probe per version (`agora_node::codex_probe`). At a fresh launch of a kind with this layout, the node
  asks its program `--version` and, the first time it sees that version, starts it as `<program> <flag> app-server` and again without
  the flag, each in a scratch Codex home under its data folder holding only a test plugin (`shared-with-agents-probe`), with nothing of
  its environment but `PATH` (and what Windows needs to start a program): `initialize`, `initialized`, then `skills/list`. The version
  loads skills only when the plugin's skill is listed with the flag, under the plugin's name and id, and not without it (a Codex that
  loaded every cached plugin would give an agent's skills to the person's other sessions). The result is kept per version
  (`shared-items/codex-probes.json`, the last 32). A version that fails, or a program that says no version in 10 s, gives no skill
  and writes nothing in the Codex home, said once per item as `share.refused` with reason `skills_not_loaded`. Checked on macOS
  against codex-cli 0.174.0 with the probe's own environment (listed with the flag, nothing without it). Tests:
  `crates/agora-node/tests/codex_probe.rs` against `agora-fake-agent`'s `--version` and `app-server` (also one that lists every
  cached plugin, and one that lists none), `shared_items.rs` for a version whose probe failed.
- Slice 4 (t-2316): `manifests/agents/codex.toml` has `[skills] layout = "codex_plugin_cache"` with
  `flag = ["-c", 'plugins={"{plugin_id}"={enabled=true}}']` (its `min_engine` was 21 already), so Codex agents get the owner's
  skills; the window names both new refusals (`skill_policy_file`, `skills_not_loaded`) in words, and its skill form names Codex
  among the kinds that load skills. Test: `crates/agora-adapters/tests/shipped_manifests.rs`
  `codex_loads_shared_skills_as_its_own_plugin_enabled_by_its_flag`. A real Codex session invoking a shared skill stays a person's
  check.
- Decision 7, schema step (t-2316): `SharedItemRef.not_given_code` (3, empty when given) and the capability
  `share.items.not_given`, offered by nobody yet (reserved on both sides in `hubcli.rs`). Golden fixtures in
  `schema/fixtures/shared-item-not-given/`, checked by `crates/agora-protocol/tests/shared_item_not_given.rs` (a given item encodes
  to the bytes of before).
- Decision 7, build step (t-2316): the node offers `share.items.not_given` and the hub agrees on it. An agent's start lists what it
  was given, then each skill of its scope its launch refused, with the reason (`SharedItems::started_with`; each launch says it anew,
  and a run taken up after a node restart says both again, from what the ledger kept of its start: `Entry::shared_not_given` keeps
  each item not given with its reason word, apart from the given ones; t-3174, test
  `a_taken_up_run_says_the_shared_items_it_was_started_with`). The node's uplink
  sends a hub that did not agree the start without them (`gated_events::for_link`). The hub keeps the code in the agent's snapshot
  (`projection.rs`, `server/client.rs`), and leaves out an item whose code is not a plain reason word. Tests: `gated_events.rs`
  `an_agent_start_names_its_items_not_given_only_on_a_link_that_agreed`, `shared_items.rs` (the Codex test's started-with list),
  `ledger.rs` `shared_items_are_kept_across_a_reopen`, `projection.rs`
  `the_snapshot_says_which_shared_items_each_agent_started_with`. A start held without its items not given and resent whole after
  the hub agreed (or the reverse) is one event to the hub's resend check (`session.rs` `same_resend`, through
  `gated_events::without_items_not_given`; test `an_agent_start_held_without_its_items_not_given_and_resent_whole_is_one_event`).
  The window counts them apart on the agent's shared chip ("1 not given") and says why in Settings' refusal words (fd55abc47).
  `kind_takes_no_skills` (t-2983, ADR-0155 point 11): an agent of a kind with no `[skills]` that connects to the mesh (a terminal kind
  with `[mcp]`, every adapter when the node has a mesh) names each skill of its scope as not given with that code at a start or a
  resume (`SharedItems::skills_not_taken`); it is not said as a refusal on the machine, since agents of other kinds there get them.

**Open question (with a proposed answer).** One plugin per agent, rather than one per set of skills shared by agents with the same
scope: yes, simpler removal, and the cache holds a few small folders. (Codex's `--no-daemon`, so a launch never depends on Codex's
rule that `-c` means embedded, is a separate change to its manifest, not part of this amendment.)

## Amendment C (Accepted 2026-12-05, proposed 2026-12-04, step 3b): a kind that takes one MCP file gets one file, outside the worktree

Accepted (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a)). Origin: the follow-up "Shared MCP servers for WrongStack"; agent-113's assignment (2026-12-04).

**Context.** Decision 5 gives a kind the shared servers through the file it already takes for the mesh server, or a second one:
Claude Code takes `--mcp-config` again (`[mcp] shared_flag`), Codex takes them as flags (`server_flag`). WrongStack takes
`--mcp-config <file|json>` too, but given twice the last one replaces the first. Checked on gmktec on 2026-12-04 with WrongStack 1.7.31
in its setup mode (`--provider wrongstack-setup --model no-api-key`: no account, nothing sent to a provider), a scratch `HOME` and two
stub stdio servers that mark their start: `--mcp-config A --mcp-config B` starts only B's servers, `B A` only A's, one file holding
both starts both. A `shared_flag` for WrongStack would therefore drop the agent's own `agora-mesh` server whenever it gets a shared
one. The mesh server's file is in the worktree (`[mcp] path`, `.agora-mcp.json`), and the shared servers' file is outside it
(`<data>/shared-items/agents/<agent>.json`, readable by the agent's user only, removed when the agent ends) because a shared item's
definition is the owner's and must not land in a repository (decision 5).

**Decision (proposed).**

1. **A manifest key says the kind takes one file.** `[mcp] shared_in_config = true` (a new engine version; only with
   `method = "cli_flag"`, `format = "json"` and a `flag` naming `{config_file}`; not with `shared_flag` or `server_flag`).
2. **What the node writes.** For such a kind, when the agent gets at least one shared server, the node writes `agora-mesh` and the
   shared servers into the one file it already keeps outside the worktree for that agent (`<data>/shared-items/agents/<agent>.json`,
   the same mode, the same removal when the agent ends), and `{config_file}` in `flag` names that file. `agora-mesh` comes from the
   same code that writes the worktree file, so the two never differ. A shared item named `agora-mesh` is not given to such an agent
   (refused with a new reason, `reserved_name`), so it cannot take the mesh server's place in the one file. The
   worktree file is written as today, so a person who runs the tool by hand in that folder still gets the mesh server.
3. **Without shared servers nothing changes.** An agent that gets none is launched exactly as today, with the worktree file.
4. **Secrets as today.** A server that names a secret is still the launcher line of Amendment A (no value in the file); a URL server
   with secret headers is still the bridge of ADR-0133. The mesh server's entry names only the agent's own socket, which the agent
   already reads from the worktree file.
5. **WrongStack's manifest** gets `shared_in_config = true` once built, with the check above in its comment; its started-with list
   and the window's Shared section then say it takes shared servers.

**Alternatives.** Move every kind's mesh server out of the worktree: wider, changes what a person running the tool by hand gets,
and gains nothing for kinds that take a second file. A `--mcp-config` with inline JSON: puts the shared definitions on the command line,
where any process of the user can read them. `--strict-mcp-config`: unrelated (it drops the person's own WrongStack servers).

**Tests.** `agora-fake-agent` only: a fake kind with `shared_in_config` records its argv; with a shared item, one `--mcp-config`
naming the file outside the worktree that holds both entries; without one, today's flag and file; the file is gone when the agent
ends; the manifest is refused with `shared_flag`, `server_flag`, another method or format, or below the engine. A real WrongStack
session listing a shared server's tools stays a person's check.

No schema change. Open question (with a proposed answer): keep writing the worktree file for such a kind when it gets shared
servers: yes (point 2), since the person's own runs in that folder use it.

**Built (2026-12-05, t-2318).** Engine 22, `[mcp] shared_in_config` (`McpSpec::shared_in_config`), refused as point 1 says
(`mcp.shared_in_config`). `agora_adapters::inject::config_json` writes the one file: the shared servers as `shared_json` writes them,
then `agora-mesh` from `mesh_entry`, the code the worktree file's `json_config` uses too, put in last so nothing takes its place.
`config_file_args` fills `flag` with `{config_file}` naming that file, and the node puts those arguments where the worktree file's
were (the flag is given once, so this holds when WrongStack makes `--mcp-config` repeatable). The worktree file is still written.
A relaunch (`Supervisor::relaunch_one_file`) names the one file while it is there after the restart's pruning, its `agora-mesh` made
again from the agent's endpoint now (a take-up from the holder may come from a node started from another place), and otherwise the
worktree file, so a restarted agent never leaves the mesh. An agent taken up from the holder finds the file kept for it as
`kept_servers_file` leaves it. Both prunes keep the `agora-mesh` entry (it is no shared item): `prune_unknown` keeps it by name,
and `prune_for_restart` and `kept_servers_file` never match it. The refusal of point 2 is built for **every kind**, not only such
a kind (agent-191, 2026-12-05). `judge` refuses an MCP server item named `agora-mesh` with `share.refused`/`reserved_name`, when it
is taken and again at the next look for one kept from before. Before, Claude Code's file and Codex's flags left it out silently
while the started-with list still named it. A skill of that name is no server and stays allowed. Checked on WrongStack 1.7.39 on
blackview (setup mode, scratch home, no account): one file holding `agora-mesh` and a shared stub starts both, and both still start
beside a URL entry that cannot be reached and a program that does not exist, so one bad shared entry does not take the mesh server
down. Tests: `manifest.rs` `shared_in_config_needs_one_json_file_named_by_its_flag_from_engine_22`, `inject.rs`
`the_one_file_holds_the_mesh_server_and_the_shared_servers`, `shared_items.rs`
`a_server_named_like_the_mesh_server_is_refused_for_every_kind` and `the_mesh_server_in_the_one_file_survives_every_restart_prune`,
`supervisor/tests.rs` `a_kind_that_takes_one_mcp_file_names_the_one_file_while_it_is_there` (the take-up), and
`crates/agora-node/tests/one_mcp_file.rs` (a stand-in agent that records its arguments, as the other launch tests use: one flag
naming the one file, the restart after a prune, the worktree file once the one file is gone, and no change without shared servers).
The one file is the servers' file the node already removes when the agent ends (`SharedItems::agent_ended`).


**WrongStack 1.8.3 merges two files (t-4563, 2026-12-08); the one file stays.** Probed offline on blackview in WrongStack's setup mode
(`--provider wrongstack-setup --model no-api-key "say hi"`, a scratch `HOME` and `WRONGSTACK_HOME`, no account) with stub stdio servers
that log their start: `--mcp-config alpha.json` alone starts only alpha; `--mcp-config alpha.json --mcp-config beta.json` starts both
(its `--help` now says "repeatable, merged"); two files that name the same server start only the later file's. The releases checked
before (1.7.31, 1.7.39) replaced the first file, and the manifest engine has no gate on the tool's version, so a `shared_flag` would drop
`agora-mesh` for an agent of an older WrongStack that gets a shared server. `shared_in_config` gives the same servers on every version,
so WrongStack keeps it; a `shared_flag` for it waits for a version gate, an engine feature of its own if another kind ever needs one.