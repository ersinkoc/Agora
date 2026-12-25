# 0190. A host protocol for terminal agents
Status: Accepted 2026-12-18 (the maintainer, relayed by agent-224: "hepsine önerdiklerin ile evet"; the four questions as recommended)
See [ADR-0200](0200-needs-you-answers-a-terminal-agents-question-in-place.md) (2026-12-21): answering a terminal agent's question from the window; its layer C would let host events carry the question and take the answer.
Date: 2026-12-18
Task: t-10407

Proposed (and accepted the same day, see Status) by blackview/agent-249 for the project leader (agent-224), from the leader's exchange with the WrongStack developer and
the maintainer's relay (the source of the WrongStack side below). The maintainer accepted it on 2026-12-18 with the recommended answers (the end of this record). Building starts after the 0.3.85 tag. No
schema change comes with this record.

Builds on [ADR-0118](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) (a terminal agent reports its own
state on its mesh socket), [ADR-0147](0147-an-idle-agent-is-told-when-messages-wait-for-it.md) (telling an idle agent),
[ADR-0158](0158-only-an-agents-own-processes-speak-on-its-mesh-socket.md) (only the agent's own processes speak on the socket) and
[ADR-0175](0175-every-agent-stays-on-the-mesh.md) (mail reaches every agent through its own route). Spec sections it extends:
[`mesh-tools.md`](../specs/mesh-tools.md) "A terminal agent reports its own state (ADR-0118)" and "Telling an idle agent (ADR-0147)";
[`agent-manifest.md`](../specs/agent-manifest.md).

## Context

A terminal agent is reached today by three routes, each built around a tool that does not know Agora:

- its **state** is read from the screen by the kind's rules, or reported by hooks the node writes into the tool's own settings file
  (`[hooks]`, Claude Code and Codex only);
- its **mail** reaches it through those same hooks (ADR-0175 decision 1: a context line during a turn, a blocked stop at its end),
  or, for any other kind, as text typed into its input box (the typed wake, ADR-0167 Amendment A, ADR-0147);
- its **mesh tools** come from an MCP server the node injects (`[mcp]`).

WrongStack has no hook system the node can write into, so it is on the screen and the typed wake: its input box reads one line,
the notice often does not fit, and every release can change its screen. WrongStack's developer has built the other half instead: when
started with `--from-agora` the tool acts as a **host**. It reports its own lifecycle on the agent's report socket, takes a wake as an
MCP notification and acknowledges it, and says which protocol version it speaks (`wstack --version --json` names `hostProtocol`).
Host mode starts only with that flag, so a person who runs `wstack` by hand sees no change. The maintainer's relay is the source
for that side.

This record is the node's half: what the node asks of such a tool, what it sends, what it accepts, and what happens when either
side is older. The protocol is **general**: any tool that can speak it is a host (a manifest says so); WrongStack is the first.

## Decision

### 1. A manifest `[host]` section turns host mode on, and the node checks what the tool says

```toml
[host]
args = ["--from-agora"]                 # added to the launch command
probe = ["--version", "--json"]         # run once; its JSON answer must hold hostProtocol.version
version_path = "hostProtocol.version"   # dotted path in the probe's JSON: the tool's own host protocol version
versions_path = "hostProtocol.agoraVersions"  # dotted path to the list of Agora protocol versions the tool can speak, e.g. [1, 2]
min = 1                                 # the lowest protocol version the node will host
```

- `min_engine` 42 (39 when this record was written; see the build note). An engine that does not know the section refuses the
  manifest as it refuses any section above its engine, so an old node never half-reads it.
- **The probe.** Before the first launch of the kind's program (and again when the program file changes: path, size and
  modification time), the node runs the probe command once, as it runs a version command for `[update]` (ADR-0166): the kind's own
  program, the fixed argv above, no shell, the node's environment less the agent variables, at most 3 s and 64 KiB of output,
  never confined (it is the tool's own `--version`). The answer is kept in memory. Anything but a JSON object with an integer at
  `version_path` and a list of integers at `versions_path` means "not a host". `wstack --version --json` now shows
  `hostProtocol.agoraVersions: [1, 2]`.
- **If the tool's list holds at least one version from `min` up to the highest the node speaks**, the node adds `args` to the launch command and gives the kind the host variables (decision 5). **If not**
  (an older tool, a failed probe, a timeout) nothing of host mode happens and the kind runs as today: screen rules, typed wake.
  The node says which it chose in `agora doctor` (`host-protocol`: the kind, the version the tool reported, `host` or `screen`).
- A **person's own** `wstack` is never started in host mode by the node's absence: the flag comes only from this section, and the
  tool starts host mode only with the flag.

### 2. What the host reports, and which reports carry mail

The host sends the report line of ADR-0118 unchanged in shape (`agora/report_state`, first line of a connection of its own, token,
`seq`, `session_id`), with `event` naming what happened, from this closed list (words of `A-Za-z0-9_`):

| `event` | `state` | meaning |
|---|---|---|
| `session_start` | `idle` | the session began or was resumed (carries `session_id`; the ADR-0118 Amendment B rules for `resume` and `clear` apply as for Claude Code) |
| `turn_start` | `working` | a turn began |
| `tool_end` | `working` | a tool call ended (mail may be offered, below) |
| `turn_end` | `idle` | the turn is over and the host is about to wait for the person (mail may block, below) |
| `approval_request` | `blocked` | the tool asks the person to approve something |
| `approval_resolved` | `working` | the person answered |
| `input_request` | `blocked` | the tool asks the person a question |
| `input_resolved` | `working` | the person answered |
| `route_changed` | the current state | provider, model or effort changed mid-run: a report carrying the state the run is in now, nothing else new. Version 2 only: a host sends it only when `AGORA_HOST_PROTOCOL >= 2` and stays silent below that (the fields themselves are decision 8) |
| `exit` | `done` | the host ends normally |
| `exit_error` | `done` | the host ends on an error (the node still reads the process's exit status itself; no error text or code is taken from the report) |

An unknown `event` word is accepted as a plain state report with no event meaning (so a newer tool's extra event never breaks an older
node), and counted in `agora doctor`. ADR-0118 decision 4 holds unchanged: a report is applied at once and the screen corrects it; a
question on screen replaces a reported `idle`; a report never approves, types or dispatches anything. The limits stay: 4 KiB a line,
20 reports a second, `seq` rising.

**Mail answers.** The answer to a report may carry `"mail": {"say": "context" | "block", "count": N}` exactly as ADR-0175 decision 1:
`context` may come in the answer to **any** report of a turn (`turn_start`, `tool_end`), once per newest item; `block` only in the
answer to `turn_end`, at most 3 in a row per run, never twice for the same items, inside the run's 20 wakes an hour and
`mesh.wake_terminal` (decision 3 below). Never a body, sender, subject or item number: the host puts its own fixed words in front
of the model, and the model reads bodies through the `inbox` tool with their provenance (mesh messages stay untrusted data). The
`stop_hook_active` and `stand` parts of ADR-0175 do not apply: a host has no hook that can loop, and standing by is the wake of
decision 3.

### 3. The wake: a notification and an acknowledgement, with the budget of the typed wake

For a run in host mode the node does **not** type a notice. When the conditions of ADR-0147 for telling an agent hold (the same
unread rule, the same 20 s age, the same consent `mesh.wake_terminal` and `agora agent standby`, the same person-was-here quiet
time, the same 5 minute gap), the node sends, on the run's mesh connection, so that `agora mesh stdio` carries it to the tool's MCP
client byte for byte (the bridge never interprets lines from the node):

```json
{"jsonrpc":"2.0","method":"notifications/agora/unread","params":{"unread":3,"direct":2,"kinds":["message","ask"],"from":"agent-7","notice_id":"…"}}
```

- `unread` and `direct` are counts (ADR-0147's unread; `direct` is the part that is not a channel post). `kinds` is the sorted set of
  item kinds among them (`message`, `ask`, `reply`, `handoff`, `task_accepted`). **Counts and words only, never text.** `from` is
  optional; see Question 1.
- `notice_id` is new for every notification the node sends and **a retry reuses it**, so the host can tell a repeat from a new wake.
- A notification with `unread: 0` is sent once when the read mark catches up (the agent read its mail) so the host can drop what it
  showed. It is not a wake and costs no budget.
- **The acknowledgement** is a request of its own on the report socket (a new connection, like a report, token first, no
  `initialize`): `agora/notify_ack` with `{token, notice_id, accepted, turn_started, reason}`, `reason` one of `ok`, `busy`,
  `approval_pending`, `disabled`, `rate_limited`. `accepted: true` with `turn_started: true` means the host started a turn because of
  it. The node records the outcome in `mesh-notices.log` as `host_notice <agent> count=<n> <accepted|reason>` (t-11064: `accepted
  turn_started` or `accepted not_started reason=<word>`, docs/specs/mesh-tools.md) and answers
  `{"accepted": true}` (or `agent.report_refused` for a stale `notice_id`, a wrong token or a peer outside the agent).
- **No acknowledgement within 5 s is "unreached"**: the node sends once more (same `notice_id`) and, if that is not acknowledged
  either, records `unreached` and leaves the item to the next route (the typed wake is **not** used for a host-mode run: a host that
  cannot answer is not typed into; the sender is told as for any unreached item, ADR-0175 decision 6).
- **The budget is the typed wake's.** A wake sent (acknowledged or not) counts in the run's 20 wakes an hour, shared with mail
  blocks and `mesh.wake_terminal` as ADR-0175 decision 4 says (`off` sends nothing; `leader` counts only the bound leader's items;
  `any` every direct item). `busy`, `approval_pending` and `rate_limited` are not retried at once: the next try follows the 5
  minute gap. The owner's other switches (`mesh.tell_idle`, `agora agent standby ID off`) mean the same here as there.

### 4. Reading the inbox moves the read mark, so a host must not poll with it

`inbox` and `inbox_wait` hand items over and move the run's read mark (ADR-0147). A host that calls them to learn *whether* mail
exists would mark it read and hide it from the unread rule and the wake. So a host-mode run learns counts only from the
notifications and from `mail` answers; it calls `inbox` when its model or its person asks for the mail, as today. (`agent-1`-style
standby by `inbox_wait` in a turn still works: that is the model asking, not the host polling.)

### 5. The environment, including Windows

For a host-mode run the node gives the variables ADR-0118 gives a kind with hooks (`AGORA_AGENT_SOCKET`, `AGORA_REPORT_TOKEN`, a new
token for every process) and two more:

- `AGORA_HOST_PROTOCOL`: the highest version the node speaks that is also in the tool's `agoraVersions` (decision 8); the tool speaks exactly that one.
- `AGORA_AGENT_BIN`: the absolute path of the node's own program (`agora`, `agora.exe`), so the tool starts `agora mesh stdio` and
  `agora agent report` without finding `agora` on a `PATH` a service did not set.

On Windows `AGORA_AGENT_SOCKET` holds the **ready pipe name** (`\\.\pipe\…`, as the node opens it), not a folder path to build from;
the host connects to it as it is. Linux and macOS keep the socket path. The node never hands on these variables from its own
environment (ADR-0118), and a kind without `[host]` and without hooks gets none of them.

### 6. Who may use the token: what is true today, and one tightening

**What the code does today.** The report socket applies ADR-0158 on every report, before the token is looked at
(`HookReports::check_inside`, `inside`): the connecting process (`SO_PEERCRED` on Linux, `LOCAL_PEERPID` on macOS, the pipe's client
process on Windows) must be the agent's own process (`Supervisor::report_root`) **or any descendant within 64 parents**
(`agora_platform::descends_from`). A peer that cannot be read is refused. An agent with no process root (an adapter, an agent the
supervisor does not hold) is admitted unjudged (`MeshRoot::Any`). So an outsider cannot report; **a child tool the agent itself
runs, which inherits the token, can**. For hooks that is by design (the hook command *is* a child). Today that is acceptable because
a report is at the trust of the screen and the screen corrects it.

**Why host mode should be stricter.** In host mode the tool process itself writes the reports and the acknowledgements; no hook
child needs to. A forged `notify_ack` (`accepted: true`) makes the node believe a wake was delivered and stop retrying; a forged
`turn_end` asks the node for mail it would hand to the forger only; a forged `idle` hides a question the screen shows only after
`trust_ms`. All are small, but none needs a child's help.

**Proposal.** For a host-mode run the node accepts `agora/report_state` events that carry `mail` answers and `agora/notify_ack`
only from the process the node started (`peer == report_root`), not from descendants; any other report keeps the ADR-0158 rule.
One pid comparison in `inside`; no cost on the hot path (reports are 20 a second at most). Question 2 asks for it.

### 7. The generated mesh configuration never sets `lazy`

A client that starts MCP servers lazily would not start `agora mesh stdio` until the model first used a tool, so the node's
notification would have no reader. The configuration the node writes for a kind (`.agora-mcp.json`, the shared-in-config file) never
has a `lazy` key on the `agora-mesh` server, whatever the manifest says (an `[mcp]` extra that names it is refused). **A test pins it**
for every shipped kind and for a fixture with a hostile manifest.

### 8. Version negotiation and what an old node or tool does

- The node reads the tool's `agoraVersions` (probe, decision 1) and sets `AGORA_HOST_PROTOCOL` to the highest version it speaks that
  is in that list; the manifest's `min` (1 now) is the lowest it accepts. **This record is version 1**, so a v1 node always sets 1.
- **Version 2 is reserved**, not defined here: it would add optional `provider`, `model` and `effort` to `report_state` for the
  window's agent row. Those are protocol fields the node would carry into events, so **they need the maintainer's schema OK first**
  (t-10413) and their own ADR. A host sends them only when `AGORA_HOST_PROTOCOL >= 2`; a v1 node never sees them.
- **Old node, new tool.** The node's manifest has no `[host]` (or the node's engine is below 42): it never passes `--from-agora`, so
  the tool runs its ordinary terminal mode: screen rules and the typed wake, exactly as today.
- **New node, old tool.** The probe finds no `hostProtocol` (or a version below `min`): the node passes no flag and no host
  variables; the typed wake stays.
- **New node, tool whose list has higher versions too** (`[1, 2]` against a v1 node): the node sets 1, the tool speaks 1 and sends no `route_changed` and no v2 fields.
- **A tool that drops out of host mode** at run time (it exits, or stops acknowledging): the run goes back to the screen rules; mail
  falls to the next route of ADR-0175; the sender is told as for any unreached item.

**No `schema/` or protobuf change in version 1.** Everything above is the local report socket (JSON-RPC lines, as ADR-0118), one
MCP notification on the agent's own bridge, a manifest section, and two environment variables. No event, command or hub message
changes shape, so no ADR for the schema and no `agora-protocol` change is needed for this record.

## Security

- **Mesh content stays untrusted data.** Notifications and mail answers carry counts and fixed words, never message text, so nothing
  another agent wrote reaches the model through this channel (T4). `from`, if sent, is a node-verified agent id (Question 1).
- **The probe runs the tool's own program with a fixed argv.** A manifest is third-party input (T6): `probe` is limited to a fixed
  list of arguments (letters, digits, `-`), no shell, output bounded, and it never runs for a kind the owner turned off.
- **A report approves nothing** (ADR-0118). A `blocked` state shows a question; the person answers at the terminal. `approval_*`
  events never carry the decision.
- **The wake's consent is the owner's** (`mesh.wake_terminal`, `agora agent standby`), the budget is the typed wake's, and nothing
  is ever written into a person's input box in host mode.
- **Token binding** is decision 6.
- It touches the mesh and agent identity, so it is a risky change and gets an independent review before it is pushed.

## Build slices and tests

Each slice is its own commit on `main`, gated before the push; the `agora-node` side is built by agent-248, the platform pieces of
slice 2 (Windows pipe name, `AGORA_AGENT_BIN`) by agent-134 (Windows) and agent-42 (Linux/macOS review), and WrongStack's half by its
developer. Slice 5 is the fake host every other slice tests against.

1. **Manifest and probe** (`agora-adapters`, `agora-node`): the `[host]` section and its validation (`min_engine` 42, fixed probe
   argv, `min` 1), the probe with its cache and bounds, the `host-protocol` line in `agora doctor`. Tests: a fixture manifest parses;
   an unknown key, a shell word in `probe` and `min = 0` are refused; the probe's answer is read from a fake program (valid, no
   `hostProtocol`, version 0, not JSON, too long, hangs: each is "not a host"); a changed program file probes again.
2. **Launch** (`agora-node`, `agora-platform`): the flag and the four variables, a new token for each process, the Windows pipe name and
   `AGORA_AGENT_BIN`. Tests: argv and environment of a host-mode launch and of a launch that is not; the variables are not
   inherited; the pipe-name value on Windows (agent-134's machine).
3. **Reports and mail** (`agora-node` report socket): the event table, the answers with `mail`, the peer rule of decision 6 if
   accepted. Tests: every event maps to its state; an unknown event is a plain report; `context` on `tool_end`, `block` only on
   `turn_end`, never twice for the same items, the row of 3 and the budget; a forged report from a descendant is refused (if
   accepted) and from an outsider always.
4. **The wake** (`agora-node`, `agora-mesh`, `agora` bridge): the notification, `notice_id` and its retry, `agora/notify_ack`, the
   5 s rule, the budget, `unread: 0`, the log and doctor lines; confirm that the bridge passes the node's notification line to the
   client byte for byte (a test with a fake client). Tests: every `reason`; a stale `notice_id`; no ack then one retry then
   `unreached`; the budget shared with the mail blocks; consent `off`/`leader`/`any`; `inbox_wait` in a turn ends it and an agent in
   one is not told (ADR-0147).
5. **The fake host** (`crates/agora-fake-agent --host`): a terminal agent that speaks the protocol (probe answer, events, acks with
   chosen reasons, optional misbehaviour: late ack, no ack, wrong token, child-tool report). Integration tests in `crates/agora/tests`
   drive slices 1 to 4 against it, **never a real WrongStack, account or token**. Also the `lazy` test of decision 7 and the
   old-node/old-tool matrix of decision 8 (both directions fall back to the typed wake).
6. **Docs and the kind**: `mesh-tools.md` (a "A host-mode agent" section), `agent-manifest.md` (`[host]`), `error-codes.md` if a new
   refusal reason is added, the WrongStack manifest gains `[host]` once its developer's release carrying `hostProtocol` 1 ships, a
   changelog fragment, and a threat-model row for the token binding.

## The maintainer's answers (2026-12-18)

All four as recommended ("hepsine önerdiklerin ile evet", relayed by agent-224):

1. **`from`**: not in the notification in version 1 (counts, kinds and `notice_id` only).
2. **Token rule (decision 6, option b)**: a host-mode run takes mail-carrying reports and `agora/notify_ack` only from the process the
   node started, not from its descendants. The WrongStack developer is to confirm that its reports come from that process and not from
   a worker child (slice 3 tests it with the fake host).
3. **`exit_error`**: reported as plain `done`, no code or text.
4. **No fallback to typing** for a host-mode run whose host is unreached: the sender is told (ADR-0175 decision 6) and `agora doctor`
   names the run.

## Build note (slice 1, t-10433)

- **Engine 42, not 39** (the body above now says 42). Engine 39 to 41 were taken while this record waited (`[update]` check templates, the PowerShell hook
  fallback, `[resume] fork_args`). An engine 39 to 41 node would load a `min_engine = 39` manifest and ignore the `[host]` it does not
  know, which is the half-reading decision 1 rules out. So `[host]` needs `min_engine = 42`, and `ENGINE_VERSION` is 42.
- Decision 7 is pinned by `the_mesh_server_the_node_writes_is_never_lazy` (`agora-adapters` `inject.rs`). It covers every shipped kind's
  `[mcp]`, the one file of ADR-0122 Amendment C, and a shared server named like the mesh server. `[mcp]` refuses unknown keys, so a
  manifest cannot name `lazy` (`an_mcp_section_cannot_ask_for_a_lazy_mesh_server`).
- `args` and `probe` words must be options (start with `-`, agent-249's read): the probe runs unconfined, so a third-party manifest
  can never make it run a subcommand of the tool such as `update` or `login`.

## Build note (slices 2 and 3, t-10434, t-10435)

- **Launch (slice 2).** The probe asks the file the node finds for `launch[0]` (installed by Agora, the node's `PATH`, the kind's
  install folders, as `agora doctor` finds it), so `launch[0]` must be the tool itself: a wrapper (`sh -c`) is never a host. A launch
  never waits for a probe under the supervisor's lock. **Since t-12549** a start or resume waits before it takes that lock, at most
  5 s and only while the program has no answer; a probe not done by then leaves that run on the screen. The probe itself may take
  15 s; one that failed is asked again by a start 60 s later or more; and the node looks once a minute whether a `[host]` program changed. Before, the
  first run after a tool updated itself was a screen run, and one slow probe kept the kind there until the file changed again.
  A restart the node makes by itself after a crash does not wait.
  Probes are warmed at node start for every `[host]` kind not from the ACP registry; a registry kind is probed only after a launch of
  it passed the owner's policy.
- **Who reports (decision 6, answer 2).** The host sends `agora/report_state` and `agora/notify_ack` itself on the socket;
  `AGORA_AGENT_BIN` is for `agora mesh stdio`. On Windows WrongStack is a native `wstack.exe` (`PATHEXT` picks it, not
  `wrongstack.cmd`; agent-134 on WHITE), so the started process is the one that reports. Whether the tool's own process, and not a
  worker it starts, opens the connection is for its developer to confirm.
- **Sessions.** A host binds the first session id it reports by ADR-0118 decision 6, as any kind that learns its id, and never takes
  another one afterwards (**since Amendment F it follows a new one**). ADR-0118 Amendment B's switch in the middle of a run (`resume`, `clear`) needs a proof that the new id is
  this run's, which WrongStack's session layout does not give yet (its ids are read from file contents, not chosen by the node or
  named by the file): not taken; a follow-up.
- **No stand for a host.** A report line asking to stand by (`stand_s`) from a host-mode run is refused `event`: standing by is the
  wake of decision 3.
- A taken-up host run (from the holder, after a node restart) keeps no token or mode on the new node: it is marked "host, unreachable
  until its next launch" and never typed into (slice 4).

## Build note (slice 4, t-10436)

- **Where the wake goes.** The line is written on the run's own mesh connection once it is initialized (the node holds it until then,
  at most 2 s, and then records `unreached`): `agora mesh stdio` passes it on byte for byte. The node does not choose among several
  connections of the run: each initialized one gets it once.
- **First turn.** A host-mode run is never typed into, so its first `working` report is its first turn for Amendment C of ADR-0147, and
  it closes the run's startup window as an entered first prompt does.
- **Hold.** A wake declined, unanswered or with no connection to send it on holds the run for the repeat time, so a host that never
  acknowledges is not asked once a minute; an accepted one ends the hold, and the `mesh-host-unreached` doctor line, at once.
- **Budget.** The hourly standby budget (ADR-0167) counts a wake that reached the host whether it took it or not; one that found no
  connection costs nothing.
- **A host that stops acknowledging** (decision 8's "drops out", t-10471) stays a run in host mode: it is never typed into (the
  maintainer's answer 4), is held for the repeat time after each unreached wake, and `agora doctor` names it. Only its state detection
  could fall back to the screen, and it does not: its state still comes from its own reports while it sends them.

## Amendment A. Version 2: the provider, model and effort a host runs (t-10413)

Status: Accepted 2026-12-18 (the maintainer, about 20:15, relayed by agent-224: "evet")
Date: 2026-12-18
Task: t-10413

Proposed by gmktec-ubuntu/agent-42 for the project leader (agent-224), from the maintainer's wish of 2026-12-18 ("Agora shows the
provider, model and effort a WrongStack terminal actually runs, and can start it with them"). Decision 8 reserved version 2 for these
values and asked for the maintainer's word and a record of their own first; this is that record. **No `schema/` or protobuf change**:
the values travel on the local report socket and are carried into events that exist today. Built after slice 6 and t-10413's launch
settings land (machines on 0.3.86 first): the node (a), the window with the open point (b), the docs (c).

**Why.** A host's run can change its provider, model or reasoning effort inside its own screen after it started (WrongStack's TUI
does), so the values it was started with (the launch settings, ADR-0066) stop saying what it runs. The window already shows Claude
Code's "model · effort" line; a WrongStack tile should read the same and stay current.

**1. What version 2 adds.** Three optional parameters of `agora/report_state`: `provider`, `model` and `effort`, each a string. A host
sends them on `session_start` and on any later report once one of them changed, `route_changed` among them (the event decision 2's
table already names, version 2 only). It sends them only when `AGORA_HOST_PROTOCOL` is 2 or more; below that it sends none, as the
table says for `route_changed`. An empty string says the value is not known now. Nothing else changes: version 2 is version 1 plus these
three parameters and `route_changed`.

**2. How the node takes them.** The node speaks versions 1 and 2 (`host_probe::HOST_PROTOCOL` = 2) and sets the highest one both lists
hold, as decision 8 says (WrongStack 1.8.16 lists `[1, 2]`, so 2). It reads the three parameters only from a run in host mode at
version 2, and only from the process it started (`peer == report_root`, the rule decision 6 set for mail and acknowledgements); from a
process the agent started in turn, a report keeps its state and its three values are dropped. Each value must be a plain value, the
rule of a launch setting (`agora_adapters::manifest::valid_setting_value`: an ASCII letter or digit first, then letters, digits and
`. _ : / @ + -`, at most 128 characters), and must not contain `://`; a value that fails is dropped alone (the report still counts).
The values are never logged or audited. A reported value never becomes part of a command line: a resume uses the launch settings the
run was started with (`[sessions] launch_args`, ADR-0179), never what the run reported later.

**3. Where the values go (existing events).** The window's "model · effort" line already reads, in order, `AgentSessionOptions.
current_model`, the `AgentSessionConfig` option of category `THOUGHT_LEVEL`, the launch settings and `AgentUsageReported.model`
(`apps/web/src/net/view.ts`, `modelAndEffort`), and the hub keeps both session events per agent. So when a value changes, the node
sends, at most once a second per agent (the latest values win):

- `AgentSessionOptions { agent_id, current_model: <model> }`, with no modes and no models listed;
- `AgentSessionConfig { agent_id, options }` with `{ id: "effort", category: THOUGHT_LEVEL, type: SELECT, current: <effort>, choices: [] }`
  and `{ id: "provider", category: MODEL_CONFIG, type: SELECT, current: <provider>, choices: [] }`. The option names stay empty: the
  window labels them from their category and id (no text from Rust).

A version 1 run, a screen-mode run and every other kind send none of these, as before.

**4. Old and new.** An old node never sets 2, so a version 2 tool sends no values and the line comes from the launch settings. A new
node and a tool that lists only `[1]`: the same. A new node and a version 2 tool: the line follows the run.

**5. Open point, checked before the window step is built.** The window must not offer a picker for a terminal agent whose session
options have no choices: `SessionBar` and the prompt box render model and option pickers from these events, and `AgentSetModel` and
`AgentSetConfigOption` are refused for a terminal agent. If they would show, the fix is in the window (no picker without choices, or
none for a terminal agent), never in the schema.

**6. Security.** The values are the host's own words, untrusted text shown to the person as written, never a sender's or another
agent's (T4 holds: nothing from the mesh rides here). They are bounded and plain (point 2), taken only from the run's own process, and
never put on a command line. A child tool holding the token cannot change what the window shows. T158 (the host-mode row) gains this half sentence.

**7. Build slices, after the maintainer's word.** (a) Node: version 2 negotiation, the three parameters with their rules, the events,
the per-second limit; tests with the fake host (`report = "session_start"` with values, a later `route_changed`, a child's values
dropped, a bad value dropped alone, a version 1 run that never sends them). (b) Window: the open point, and the WrongStack tile's line;
a test with the events as the hub sends them. (c) Docs: mesh-tools.md (the host-mode section), this record's build note, T158.

**Question for the maintainer.** Version 2 as above (three optional plain values on the existing report, carried into the existing
session events, no schema change): yes or no?

## Build note (Amendment A, slice (a): the node, t-10413 part 2)

- `host_probe::HOST_PROTOCOL` is 2: a tool listing `[1, 2]` (WrongStack 1.8.16, the fake host) is started with
  `AGORA_HOST_PROTOCOL=2`; one listing only `[1]` still gets 1. `host_events` knows `route_changed` at version 2 only (the state its
  line says, no mail); at version 1 it stays an unknown word.
- The mesh server reads `provider`, `model` and `effort` (strings only) from a report line and hands them on only after the report was
  taken (process, token, `seq`). The node keeps them only from a run in host mode at version 2 and only when the peer is the process
  it started (`peer == report_root`); each value is checked alone (`host_values::plain`: empty, or a launch setting's plain value
  without `://`). Nothing of them is logged or audited.
- `host_values::RunValues` (plain data) keeps per agent and run the values last sent and the latest waiting ones; a report that
  changes nothing sends nothing, a new run starts afresh, at most 1024 agents are followed. The event sink records them at once when
  the agent's last send is a second old or more, else on the supervision tick once it is (`flush_host_values`, next to
  `flush_usage`): `AgentSessionOptions { current_model }` with no modes or models, and `AgentSessionConfig` with `effort`
  (`THOUGHT_LEVEL`) and `provider` (`MODEL_CONFIG`) selects, no names, no choices, an option left out while its value is empty.
- The fake host's script steps take `provider`, `model` and `effort` for `report` and `child_report`. `tests/host_values.rs` covers a
  version 2 run's `session_start` with all three, a child's `route_changed` (taken, its model never sent, also past the gap), a bad
  effort and a provider with `://` each dropped alone, an empty model, and (Unix: a script tool that lists `[1]`) a version 1 run
  whose values are never taken. Removing the own-process check or the version check each turns it red.

## Amendment B. A wake's answer reaches the sender and the window (t-11064)

Status: Accepted 2026-12-19, the maintainer's "1 ve 2 için evet" (relayed by agent-224, about 12:50), schema included, with
every recommendation: W0 (`features_path`, the exact `standby` word), W2 (`UnreadWakeOutcome`, `AgentUnreadChanged.wake_outcome = 6`,
`AgentSnapshot.unread_wake_outcome = 69`, `mesh.unread_wake_outcome.v1`), S1 (`delivery_outcome`, `mesh.wake_notice.v1`) and identity
option (b) (`workspace_status`'s `you: true` row)
Date: 2026-12-19
Task: t-11064

### Context

Decision 3 gives the host's acknowledgement three facts: `accepted`, `turn_started` and a bounded `reason`. The node's own
`mesh-notices.log` keeps only `accepted` today (a no-schema line naming them is drafted under t-11064, not yet on main); neither a sender nor the window sees them. `send_message`'s `wake` / `wake_reason`
answer is computed before the wake is tried (`Mesh::delivery_estimate`) and is only an estimate: the spec says it proves no turn
began. The window's unread/wake chip reads `AgentUnreadChanged.wake_reason` (`UnreadWakeReason`: no leader, different leader, first
turn, busy, local policy); it has no value for an accepted wake and cannot tell "started" from "accepted, waiting". Issue #1286's
last part asks for both.

No existing message carries this to the window safely: appending values to `UnreadWakeReason` would be shown by an older window as
its Fluent `*[5]` fallback ("Message wake-ups are off") because it has no other fallback, and the sender's synchronous `send_message`
answer cannot carry an acknowledgement that arrives after the quiet period and up to 5 s of acknowledgement wait.

### W0: reading the host's feature word (WrongStack's report, white/agent-154)

**Correction (2026-12-19).** An earlier wording said ADR-0147 Amendment C bars a person-started host run from the wake. That is
wrong for a host run the machine's `mesh.wake_terminal` covers (or the owner enrolled): `Route::Host` is a terminal route
(`Route::is_terminal`, asserted for Host and Terminal at `crates/agora-node/src/mesh_notice.rs:2363`), the machine's covered
set is built from terminal routes (`crates/agora-node/src/daemon/workers.rs:1043-1054`), `Seen.machine` is true for it (`:1160`),
and `tick` treats it as a standby run (`mesh_notice.rs:1020-1029`) whose gate passes at `:1114`. With `mesh.wake_terminal = any`,
a person-started host run is woken and the audit says `host_notice agent-289 count=N accepted` (seen in
`~/.agora/data/mesh-notices.log` on blackview, 2026-12-19). The `helper` person-started bar only gates `told_by_policy`
(`policy.covers(kind) && helper`) for a non-standby notice; it does not block a host run covered by `mesh.wake_terminal` or
enrollment.

What is missing is the probe's feature list. Today `host_probe` reads only `version_path` and `versions_path`
(`crates/agora-node/src/host_probe.rs:83-101`), and `HostSpec` has no feature path
(`crates/agora-adapters/src/manifest.rs:400-413`), so the node cannot read WrongStack's `hostProtocol.features` word `standby`.
WrongStack 1.8.17 (working tree) lists `standby` under `hostProtocol.features` for the TUI surface only (CLI and ACP do not list
it), with wake-as-turn the default under `--from-agora`.

**Proposed decision (W0, no new wire message).**

- `[host]` gains an optional `features_path` (a dotted path like `versions_path`, at most 128 bytes; `hostProtocol.features` for
  WrongStack), a JSON array of at most 16 strings of at most 32 bytes each. Absent means no features. Unknown words are ignored, and
  a malformed list gives no features rather than refusing host mode. The list is cached with `Choice::Host` in the probe's answer
  (`host_probe.rs:169-176`).
- Key the host rule on the exact feature word `standby` per probe answer: a host-mode run whose probe features include it is a
  host whose surface can take the direct-mail wake as a turn (WrongStack TUI under `--from-agora`); a surface that does not
  advertise it is not assumed to support standby wake-as-turn. The existing direct-mail wake path is unchanged: covered by
  `mesh.wake_terminal` or enrollment (`mesh_notice.rs:1020-1029`), direct items only (`:1036-1046`), the same first-turn gate
  (ADR-0190 decision 3), quiet time after a person's key in the host's own screen (`:1877-1879`), the same 5 minute gap after
  `busy`, `approval_pending`, `rate_limited` or no answer (`:432-434`), and the same 20 wakes an hour budget shared with mail
  blocks and `mesh.wake_terminal` (`:1147-1165`). No person-started bypass is added, because the covered host path already wakes
  as verified above.
- No new wire message, event, capability or schema: the feature is local to the node's probe and host rule; the wake remains
  decision 3's notification and acknowledgement.

### Identity for a host run

Today a host run gets no identity variable: `AGORA_AGENT_ID` is absent from the node and the docs, and the host environment is
exactly the four variables of `HOST_ENV` (`crates/agora-node/src/supervisor/host_launch.rs:16-21,66-78`): `AGORA_AGENT_SOCKET`,
`AGORA_REPORT_TOKEN`, `AGORA_HOST_PROTOCOL`, `AGORA_AGENT_BIN`. The socket and token bind the run to its agent; the host starts
its mesh bridge as `agora mesh stdio --socket $AGORA_AGENT_SOCKET` and reports with `AGORA_REPORT_TOKEN`
(`crates/agora-fake-agent/src/host.rs:310-326` and `:179-184`).

- **Option (a): a fifth variable `AGORA_AGENT_ID`.** The run's mesh id, display only, never a credential. It does not exist
  today; it would add one variable to `HOST_ENV` and `host_variables` and a value the node takes from the agent record at launch.
- **Option (b): ask the mesh for the self row.** This exists today without a new variable: `workspace_status {}` returns
  `agents: [{ id, ... , you }]` (`docs/specs/mesh-tools.md:772-774`) with `you: true` on the caller's row
  (`crates/agora-mesh/src/awareness.rs:342,450`), and `agents_list` includes the caller
  (`crates/agora-mesh/src/broker.rs:1861-1862`). The host already has the mesh bridge through
  `AGORA_AGENT_BIN mesh stdio --socket $AGORA_AGENT_SOCKET`.
- **Recommendation: (b).** It needs no new environment variable or launch change; the host takes the `id` of the row with
  `you: true` from `workspace_status`. If a display name is needed before the first MCP call, option (a) can be added later; it
  must never be used as a credential.

### The window

- **W1: append to the existing enum.** Add `UNREAD_WAKE_REASON_STARTED = 6` and `UNREAD_WAKE_REASON_ACCEPTED_WAITING = 7` to
  `UnreadWakeReason`; the existing `AgentUnreadChanged.wake_reason = 5` and `AgentSnapshot.unread_wake_reason = 67` carry them, with
  no new fields or capability. Smallest schema addition, but an older window shows values 6 and 7 as "Message wake-ups are off"; the
  window protocol has no client capability to withhold them. Not recommended unless an old window may show a wrong reason.
- **W2 (recommended): a new outcome enum and new optional fields.** Add one enum and two fields, gated to hubs that agree on a new
  node capability; old windows ignore fields they do not know and show the current reason from `wake_reason` unchanged. The outcome
  is bounded words only: `STARTED` (the host started a turn for the wake) and `ACCEPTED_WAITING` (the host accepted it without
  starting a turn). No new event, no new client capability, no message text or id.
- **W3: a new `AgentWakeOutcome` event (and snapshot field).** Same information with a new event arm and capability; more hub storage,
  projection, session and gating code than W2 for no extra detail. Not recommended.

### The sender

- **S1 (recommended): an asynchronous delivery notice when the ack arrives.** When the node records a host wake's outcome, the senders
  of the direct items that wake counted get one words-only notice in their inbox, kind `delivery_outcome` (body
  `notice=started|accepted_waiting|declined|unreached count=<n> route=host reason=<word>`, `reply_to` the newest item's id). It is
  never counted unread and is never a wake, as `delivery_failed` and `delivery_waiting` are not. A sender on another machine is told
  through its machine as an overdue notice is (ADR-0175 decision 6), using a new `MeshPost.node_notice` word `outcome` and the
  existing body field; the hub validates and carries it only on a link that agreed on the new capability. Nothing new is stored in
  the hub's event store; the notice is the broker's existing per-recipient inbox item.
- **S2: put it in the `send_message` answer.** Not possible synchronously: the wake is tried later (unread age, quiet time, retry)
  and an acknowledgement can take up to 5 s; holding the MCP call open would change `send_message` into a blocking wait and still
  miss a declined/unreached retry. A deferred MCP response would be a larger contract change than S1. Not recommended.
- **S3: explain it only in the window.** The pane already shows the agent working when a turn starts, but the sender's own agent
  cannot read that and an accepted, waiting wake is invisible. Not enough.

### Exact schema additions (W2, recommended)

In `schema/agora/v1/events.proto`, after `UnreadWakeReason`:

```proto
// ADR-0190 Amendment B (t-11064): what the bound host's acknowledgement said for the latest wake of this agent, only with
// mesh.unread_wake_outcome.v1 and while count > 0. Words only, no message id, body or host text.
enum UnreadWakeOutcome {
  UNREAD_WAKE_OUTCOME_UNSPECIFIED = 0;
  UNREAD_WAKE_OUTCOME_STARTED = 1;
  UNREAD_WAKE_OUTCOME_ACCEPTED_WAITING = 2;
}
```

In `message AgentUnreadChanged` (`schema/agora/v1/events.proto`), after `wake_reason = 5`:

```proto
  // ADR-0190 Amendment B (t-11064): the latest host wake's outcome; sent only with mesh.unread_wake_outcome.v1, and cleared when
  // the count drops to 0 as wake_reason is.
  UnreadWakeOutcome wake_outcome = 6;
```

In `message AgentSnapshot` (`schema/agora/v1/client.proto`), after `resume_permission_reason = 68`:

```proto
  // ADR-0190 Amendment B (t-11064): the last AgentUnreadChanged.wake_outcome kept for a window that opens later; cleared with
  // unread_messages, absent when no host outcome is known.
  UnreadWakeOutcome unread_wake_outcome = 69;
```

Two handshake capability words (strings, not proto): `mesh.unread_wake_outcome.v1` for the node-hub link and
`mesh.wake_notice.v1` for the cross-machine sender notice. Both are added to `NAMED` in `crates/agora-protocol/src/handshake.rs`; the
node sends the new field and node_notice word only on a link that agreed, and the hub keeps the field only from such a link.

### What the window says

The chip adds the outcome beside the existing wake reason, in Fluent (en/tr):

- `STARTED`: en "Wake started a turn", tr "Uyandırma bir tur başlattı" (short chip: "started" / "başladı").
- `ACCEPTED_WAITING`: en "Wake accepted, no turn started yet", tr "Uyandırma kabul edildi, henüz tur başlamadı" (short chip:
  "accepted, waiting" / "kabul edildi, bekliyor").

The existing reason words stay as they are; the outcome is additional, never text from the host, a sender or a message.

### Cost

- W2 + S1: one enum and two fields in `schema/` (generated Rust and TypeScript types, schema check/golden proof); a node change to
  keep the host outcome per agent and send `wake_outcome` at most once per change (bounded, cleared with the count, rate limited like
  the existing 5 s unread change); a hub session/projection/snapshot change (kept while count > 0, cleared with it, no store schema);
  two handshake words and gated stripping; the broker/node notice path for `delivery_outcome` (local and cross-machine, bounded to
  senders of direct woke items, never unread, never a wake, rate limited as the existing notice path); window
  `model.ts`/`net/view.ts`/`UnreadChip`/`CardFace` and en/tr Fluent; tests on node (fake host ack started/accepted-waiting/declined),
  hub (kept, cleared, gated), protocol (stripped without capability) and web (chip words, old reason unchanged). No new proto message
  and no hub event-store migration.
- S1 adds no proto field: `MeshPost.node_notice` is an existing string and `MeshPost.body` already carries the bounded words; the hub
  needs a validator for the new word and the same two-machine test shape as `delivery_waiting`.
- Security: the notice and the enum carry only counts and fixed words; no sender, body, path or message id except the existing
  reply-to link to the newest item; the host's word is already bounded and checked by the existing `notify_ack` path (T158), and a
  child tool still cannot forge it.

### Questions for the maintainer

1. Accept W2 (new `UnreadWakeOutcome` enum, `AgentUnreadChanged.wake_outcome = 6`, `AgentSnapshot.unread_wake_outcome = 69`,
   `mesh.unread_wake_outcome.v1`) or W1 (append two `UnreadWakeReason` values, with the old-window mismatch it brings)?
2. Accept S1 (one `delivery_outcome` notice per sender when the host ack arrives, local and through `MeshPost.node_notice` under
   `mesh.wake_notice.v1`) rather than a synchronous `send_message` answer?
3. Build order after approval: schema step, then node + hub, then window, then docs and tests; the local audit line (t-11064 part a)
   is drafted with no schema change (agent-289's export, waits for its read before it lands).
4. Accept W0: read the host's probe feature list through an optional `[host] features_path` and key on the exact `standby` word (WrongStack TUI only, wake-as-turn default under `--from-agora`), leaving the existing direct-mail wake rules and budget unchanged and adding no wire message.
5. Identity for a host run: accept option (b) (the host reads `workspace_status` and takes the `id` of its `you: true` row; exists today, recommended) or option (a) (add a fifth `AGORA_AGENT_ID` variable, display only, never a credential; does not exist today)?

## Amendment C. Version 3: Needs you answers a host's approvals and questions (t-12314)

Status: Accepted 2026-12-21 (the maintainer, about 20:00, relayed by agent-224): yes to all three questions as recommended. (1) Build
version 3 as written, with the existing approval card and no new hub message; (2) "Allow for this session" as ALWAYS with the label
`session`, only when the host offers it; (3) decision 7's additive change to ADR-0200's unpublished question schema. The schema step
is covered by his yes; its exact proto diff goes to agent-224 before it is pushed.
Date: 2026-12-21
Task: t-12314

Proposed by gmktec-ubuntu/agent-62 for the project leader (agent-224). It builds [ADR-0200](0200-needs-you-answers-a-terminal-agents-question-in-place.md)'s
option C. The source is WrongStack's developer's reply of 2026-12-21, relayed by the maintainer (about 16:35 and 16:50), and
white/agent-167's read of their source. That code is not yet released: it is WrongStack 1.8.19, committed on their main as 37af81cd48 and ced6c068b7. agent-249
reads this amendment. Nothing is built on it before the maintainer's word; the fake host (test tooling) is built first.

### Context

Version 1 says a host's `approval_request` and `input_request` carry the event word only, so Needs you can only point to the
terminal. Version 3, on WrongStack's side, does three things:
- it puts the prompt itself in `params.request`, bounded;
- it keeps the connection that carried that report open after the node's acknowledgement;
- it takes an answer on that connection as one JSON-RPC request, `agora/answer`.

The terminal's own dialog stays open and usable all along, and the first answer wins. A host that does not get a usable
acknowledgement simply has no answer channel, and its terminal prompt works as today.

### Decisions

1. **Negotiation.** The node speaks version 3 only for a kind whose manifest sets `[host] answers = true` (a new engine). For any
   other kind its ceiling stays 2, so turning version 3 on is a manifest change, not a node upgrade. Within that ceiling decision 8
   is unchanged: the node sets `AGORA_HOST_PROTOCOL` to the highest version it speaks that the probe's `agoraVersions` lists.
   WrongStack turns answers on only at exactly 3. No feature word is read for it.

2. **The prompt report.** In version 3, an `approval_request` or `input_request` line may carry `params.request` and be up to 128 KiB,
   newline included. Every other report keeps the 4 KiB limit. The node checks a prompt line as it checks a report: the token,
   ADR-0158's process check, and the run's own session. It then:
   - always applies the line's state (`blocked`), exactly as in version 1;
   - acknowledges `{"result":{"accepted":true}}` within the 2 s budget;
   - keeps the connection only if it raises a card (decision 4). Otherwise it closes the connection after the acknowledgement, and
     the person answers at the terminal, as today.

   The request's text is the agent's own content: it is never logged and never put in the event store, except as the card's
   `detail`, which carries no secret (decision 6).

3. **The held connection.** At most one held connection per agent, and at most 32 on the node; one per agent mirrors WrongStack's
   one visible dialog. A second prompt line from the same run closes the first prompt's card (withdrawn) and its connection before
   the new card is raised. The node writes at most one `agora/answer` on a held connection and reads its one reply line (≤4 KiB),
   with JSON-RPC ids it counts itself. Nothing else is read from it: any other bytes end the connection. The connection ends, and the
   card is withdrawn, on the first of:
   - the host's `approval_resolved` or `input_resolved` for that request id, on a fresh connection (`by` terminal, agora or system;
     `decision` cancelled included);
   - the held connection closing, which is a withdrawal, never an answer (the second reply, item 3);
   - the hub link going down while the card is open (ADR-0200 layer 1's `no_one`);
   - the run ending;
   - the card's own expiry (`expires_ms`, when above 0).

   A request id is the host's. The node keys a card by the agent and that id, so the same id shown again (the developer's planned
   re-advertise after a restart) is the same card, never a second one. A request hidden and shown again comes with a new id: it
   gets a new card, and the old id's card is already withdrawn.

4. **When a card is raised**, under ADR-0200 layer 1's rules (agent-249's D1 to D6):
   - a run in host mode at version 3, with a well-formed `params.request` of a known `kind`;
   - the hub link up and a trusted signing device (D1); otherwise no card, and the line's state only;
   - the per-agent and node-wide limits, and the run's rate (6 a minute);
   - no secret in what the card would show (D5): if the node's redaction changes the rendered detail, there is no card;
   - not `truncated`. A truncated approval offers no Allow at all: WrongStack refuses one ("review complete input in terminal"). Its
     card offers only Deny and Open terminal.

   A prompt with no `params.request` keeps today's blocked card and Open terminal (the developer's rule 6).

5. **What the card is, and what goes back.** The card is the existing `ApprovalRequested`, with "asked by <agent>". `action` is the
   tool word for an approval (as for ACP), and `detail` is the node's rendering of the request: tool, input, diff, context, write
   targets, risk and source, each bounded, and the whole at most 4 KiB (D4). The node writes the answer from its own stored copy
   and the signed decision, never from a field of the resolve.

   | Person's answer | Signed as | The node sends `agora/answer` `params` |
   |---|---|---|
   | Allow once | v2, `ONCE` (binds `sha256(detail)`) | `{id, decision: "allow", scope: "once"}` |
   | Allow for this session (only when the request's `scopes` lists `session`) | `agora-approval-always-v1`, `ALWAYS`, `always_label` the fixed word `session` | `{id, decision: "allow", scope: "session"}` |
   | Deny | v2, not approved | `{id, decision: "deny"}` |
   | Deny with a note | needs ADR-0200's schema (`feedback`, v3) | `{id, decision: "deny", note}` |
   | A choice, free text, a form | needs ADR-0200's schema (`question_kind`, `QuestionItem`, `chosen`), item 7 | `choose` / `answer` as the host defines |

   - "Always" is never offered: WrongStack does not expose it over the wire.
   - A session grant lives in WrongStack's memory for that session and is never kept by Agora (ADR-0200 "Allow always" (d)).
     `AgentAlwaysAllowed` is written only after the host answered `accepted`.
   - The node writes the frame only after it verified the signature and, under the one-answer lock, that the card is still open.
   - The host's reply decides what the window hears:
     - `accepted`: the card resolves as sent;
     - `stale`: `approval.answered_elsewhere`, and the card is withdrawn;
     - `refused`, or no reply within 2 s, or a closed connection: the card is withdrawn, and the device hears
       `agent.ask_refused {reason: "host"}`.

     A refused reason string is never shown or stored.

6. **Security.** This is ADR-0200's model, with the same residual. The request comes from the agent's own process tree, over the
   token, through ADR-0158's check. Any process in that tree could send one: what it gains is a card in front of the person, bounded
   by the limits and "asked by". Only a signed resolve verified on the node answers. Mesh content never reaches the request or the
   answer. Nothing of the prompt or the answer is logged; `agora doctor` counts refusals by reason only.

7. **Questions need a small change to ADR-0200's accepted schema, before it is built.** That schema's `QuestionItem` is
   `{header, text, multi, options}` with one `other_text` per resolve. WrongStack's forms differ in four ways:
   - a question may be text only (no options);
   - each question has its own free text (`allow_free_text`);
   - a question may be `required`;
   - a form has up to 96 questions, with ids.

   The proposal, still additive and unpublished:
   - `QuestionItem` gains `id`, `required`, `free_text_allowed` and `text_only`;
   - `ApprovalResolve`'s free text becomes a `repeated QuestionAnswer {id, chosen[], text}`, signed by `sha256` of its canonical
     encoding in `agora-approval-v3`;
   - the node caps a card at 16 questions and 8 options each, and a larger form gets no card.

   Claude Code's `AskUserQuestion` (layer 2) fits the same shape, with one free text per question.

### Build order (each step read by agent-249 before its push)

1. The fake host speaks version 3 (`agora-fake-agent`, test tooling only), with no node change.
2. The node, dormant behind a manifest switch (`[host] answers = true`, a new engine):
   - the prompt line, the held connection, the card;
   - Allow once, Allow for this session and Deny;
   - tests against the fake host: Agora wins, terminal wins, stale, refused, the connection closing, the hub link dropping, a
     restart, and the same id shown again.
3. The window: the session scope's words on the card, in both themes, on desktop and phone.
4. With ADR-0200's schema step: the note on Deny, then the question cards.
5. Turning it on in `wrongstack.toml` (engine, `answers = true`), after a joint run with WrongStack 1.8.19. That needs the
   maintainer's word for a real agent.

### Build note (step 2, the node, t-12314)

Built dormant: `[host] answers` (engine 51) is off in every shipped manifest, so no run speaks version 3 until step 5.

- **Where.** `agora-node/src/host_ask.rs` holds the pure parts (the request's checks, the rendering, the frames, the reply table) and
  `HostAsks`, a sibling of layer 1's `HookAsks` rather than a generalisation of it: a host card is keyed by the agent and the host's
  request id, moves to a new connection when the same id comes again, is answered in two phases (marked answering, then settled by
  the host's reply), offers ALWAYS as `session`, and closes on its own list (decision 3), none of which a hook's question does. It
  routes its cards on the approvals' private `HOST_ROUTE`, which no adapter answer can name.
- **Threads.** The held connection stays on its mesh connection's own thread, which writes the one frame and reads the one reply
  (each look bounded by the connection's 100 ms read timeout and the 2 s deadline). The device's `ApprovalResolve` for an open host
  card runs on a worker thread of the control connection (`agora-host-answer`), which verifies, marks the card answering, hands the
  frame over and waits at most 2.5 s for the outcome, holding no lock; every other command, and a person's keys, go on meanwhile. A
  decision on a card that ended, or is answering, is answered at once on the command thread.
- **Outcomes** (agent-249's closed table): `accepted` records the decision (the session also `AgentAlwaysAllowed`); `stale` is
  `approval.answered_elsewhere`; `refused` is `agent.ask_refused` `host`, its reason matched to one of WrongStack's six strings and
  logged as a closed word only; no reply in 2 s, the connection's end, or another shape is `agent.ask_refused` `host_unconfirmed`, a
  reason this step adds, so the device never reads an unconfirmed answer as a refusal; the log says `timeout`, `closed` or `bad`.
  Every outcome but `accepted` withdraws the card.
- **Deviations from decisions 4 and 5.** A `truncated` approval raises no card at all (decision 4 says Deny and Open terminal): the
  window cannot show a card without Allow yet. Such a prompt is counted in the node's log (`cut`), never its text, so **a person sees
  nothing of it in the window until step 3's window work lands**; the terminal's dialog answers it. "Allow for this session" is
  offered and taken only while the node's `skip_permissions` policy would allow an always answer for a process of unknown
  confinement (so `confined_only` turns it off). `doctor` has no counter yet: the log carries the counts, `host ask: <agent> <word>
  (<n> this run, <m> so far)`, written for a word's first time in a run and then at its powers of two, so a run cannot flood it.
  The detail shows the input as layer 1 does, then the other shown fields as one compact JSON object. Any new prompt line with a
  request from the run withdraws the open card for another id, whether or not the new line raises one.
- **Fail closed on new words.** A scope word other than `once` and `session` (a newer WrongStack's `project`, say) makes the whole
  request bad, so it raises no card: a newer WrongStack that adds one would silently lose every card, and step 5's joint run checks
  the scopes it sends. `title` is checked but not shown (the card's heading is the tool word).
- **Not built here:** a truncated request's card (step 3), questions and the note (step 4), a node restart's held connections (they
  end with the process; the host's next prompt raises a new card).
- **Owed before step 5 turns answers on for a kind** (agent-249's read of step 2):
  - the window's "Allow for this session" says it covers every use of that tool in the agent's session and that the agent decides
    which, never "this command": the person signs only the tool word and the option `session`, and Agora can neither show nor
    revoke the host's grant;
  - the web and locale reason table knows `agent.ask_refused` `host` and `host_unconfirmed`, with the generic line for an unknown
    reason;
  - `agora doctor` shows the host ask counts (each no-card word and each outcome), which the node only logs today;
  - a truncated approval's Deny-only card with Open terminal (step 3).

### Questions for the maintainer

1. Build version 3 as above: no new wire message on the hub side, and the existing approval card for WrongStack's approvals?
   Recommended: yes.
2. "Allow for this session" as the existing ALWAYS scope, with the label `session`, only when WrongStack offers it? Recommended: yes.
3. The question schema change in decision 7, before ADR-0200's schema step is built? Recommended: yes.

## Amendment D. A host-mode run stays reachable after its node restarts (t-12464)

Status: Accepted 2026-12-22 by the maintainer, question 1 (proposed 2026-12-21 by blackview/agent-304). Question 2, the comment of
`AgentReachChanged.reason` in `schema/`, is open, so the window keeps its general word.
Date: 2026-12-21
Task: t-12464

Builds on [ADR-0118](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) Amendment E (t-12359: a run taken up
from the holder keeps its report token) and needs it on `main` first.

### Context

The holder keeps an agent running while its node restarts or updates, and the next node takes the run up. For a host-mode run that
node knows neither its token nor that it runs in host mode, so the run is neither told of mail nor typed into until its next launch
(slices 3 and 4). In the code: `adopt_held` leaves `host_protocol` empty, and `notice_route` then answers `None` for a taken-up run of
a `[host]` kind, so the run is outside every standby list and its reach is `unread` with no reason.

What this means for a person: after every restart or update of Agora, each WrongStack agent that was running goes on working and looks
normal in the window, while messages to it wait until its model happens to read the inbox or someone starts it again. An `ask` to it
runs out. Its state is read from its screen, and a change of provider, model or effort is no longer shown.

Amendment E of ADR-0118 leaves host-mode runs out on purpose, because "a taken-up run's mode is not known". This amendment makes it
known.

Shown on blackview on 2026-12-21 with a real holder, `agora mesh stdio` and the fake host (no real agent): a message woke the run after
1.6 s and its acknowledgement was taken; the node restarted, the run went on and its bridge connected again; the next message brought
no wake in the 14 s the test waited, with no route, no mode, no token and reach `unread`. The build turns that test's second half around.

Seen on WHITE on 2026-12-21, and not proven to be this case: the node started at 15:51:02 (UTC+2), a WrongStack agent that had been in
the notice log before was registered 2 s later, an `ask` to it between about 17:51 and 18:15 ran out, and the log has no notice line
for it after the restart. It is read from times and words only.

### Decisions

1. **The node's ledger keeps the mode, for the process it belongs to.** At a host launch the node writes the protocol version it gave
   the run (`AGORA_HOST_PROTOCOL`) into the run's ledger entry, beside the launch options it keeps already. The version is a small
   number and not a secret. It is used only when the taken-up process is the one the entry names (pid, start time and boot, as
   `Entry::process` gives them), and it is dropped at that process's end and at a new launch. An entry is trusted for that process
   only: when any of the three differs, or cannot be read, there is no mode. No value, or a version this node does not speak: the run
   is as today.

2. **The token comes from the holder, as for every other kind.** The exclusion of host-mode runs in ADR-0118 Amendment E ends: the node
   gives the holder their token too, and takes it back by the same rules (verified link, same agent, same pid, right before its
   terminal). The holder link stays at version 9 and gets no new frame. The token is still never written to disk (T168).

3. **Both or neither.** A taken-up run is in host mode only with both a version from decision 1 and a token from decision 2: without a
   token it could not acknowledge a wake or report, and without a version the node would not know what it understands. With one missing,
   the other is dropped and the run is unreachable until its next launch, as today.

4. **What works again, by the rules that stand.** Wakes, `notify_ack`, mail in the answer to a report, and version 2's provider, model
   and effort. Only the process the node started may use the token (decision 6 of this record), checked against the taken-up pid. The
   node still never types into such a run. A `notice_id` of the earlier node is unknown to the new one, so a late acknowledgement is
   refused as it is now, and the wake is sent afresh. The run's state comes from its screen until its first report.

5. **The program on disk does not matter.** The run speaks the version it was launched with, also when WrongStack was updated or
   removed meanwhile: the mode is read from the entry, never from the probe. A new launch asks the probe, as today.

6. **Older parts stay as they are.** A holder below link version 9 keeps no token; an entry written by an older node has no version; a
   run started before this lands has neither. All of them are unreachable until their next launch, and the first step below says so.
   **So the update that brings this still loses the host-mode runs of that moment once**: they were launched by a node that wrote no
   version. Only runs launched after it stay reachable across later restarts. The changelog entry and the guide say it.

### First step, useful by itself: say it

A run this node cannot reach for this reason gets a reason word, `host_restarted`:

- `agents_list` and `workspace_status` say `reach: "unread"`, `reach_reason: "host_restarted"`; `send_message`'s `wake_feedback` and the
  `mesh.timeout` of an `ask` (t-12408) say the same word as `wake_reason`;
- `agora doctor` names the agents (`mesh-host-restarted`), with what helps: start the agent again, with its session, when it is idle;
- the window says it on the agent's row. `AgentReachChanged.reason` can carry the word with no new field, but its comment in `schema/`
  says the reason is empty for any reach other than `none`. Letting `unread` carry one changes a published message's meaning, so it is
  question 2. Without it, the window keeps today's general "unread" word and the other two places still say it.

This step is right in every case of decision 6 too, so it stays after the rest is built.

### What was considered and not chosen

- **The holder keeps the mode and version beside the token.** It would need a link version 10 with new frames, a new holder (which is
  replaced only when no agent runs, ADR-0079) and new fixtures, to carry a number that is no secret and that the ledger can hold.
- **Ask the running process.** A new host message ("which version do you speak?") would need WrongStack to change, and the answer would
  come from the process it is meant to judge.
- **Type the notice after all.** A host-mode screen has no rules the node may trust for typing, and the maintainer's answer 4 says a
  host is never typed into.
- **Restart the agent for the person.** It ends the turn it is in. The person decides that.

### What the host does across a node restart (WrongStack 1.8.19)

Read in WrongStack's source by white/agent-169 on 2026-12-21; not yet seen in a joint run.

1. **`seq` is wall-clock time in microseconds**, always rising (`cli/src/agora/host-report.ts`). So ADR-0118 Amendment E's floor, the
   take-up's time in microseconds, works for a host-mode run unchanged: a later report is above it, one from before the restart is
   `stale`. The host protocol itself asks only that `seq` rises. A host that counts from 1 would have its reports refused after a
   take-up, so the build adds "wall-clock microseconds" to the host's rules in `docs/specs/mesh-tools.md`.
2. **A refused or failed report switches nothing off.** The next event reports again, so the run's first event after the take-up
   already sets its state.
3. **Its mesh client goes on after `mesh.unavailable`.** `agora mesh stdio` keeps running while the node is away, connects again by
   itself for up to 15 minutes and replays the client's `initialize`, so to WrongStack it is the same server process. Not traced: whether
   WrongStack would still hear notifications if it had to start that process anew (a node away for longer than 15 minutes).
4. **`notify_ack` opens a connection of its own each time**, as each report does, so nothing old has to survive.

### Security

- A wrong mode can do little: it makes the node send counts and words on the run's own mesh connection, and wait for an acknowledgement.
- The ledger is the node's own file, readable and writable by this user only. A process that can write it can already change what is
  launched. A confined agent cannot reach it (T47).
- The token gets no new reader and no new place: the row T168 covers it, with "host-mode runs too" added in the build's commit.
- It touches agent identity and the mesh, so it gets an independent review before each push.

### Build order (each step read by the reviewer before its push)

1. The reason word (the first step above), red first: a fake host kind, a node restart with the holder, then no route and the word.
2. The version in the ledger and the token for host-mode runs, with tests through a real holder and `agora-fake-agent`'s host:
   - the taken-up run is woken by a message and its acknowledgement is taken; red before;
   - a report after the take-up is taken, and one numbered below it is `stale`;
   - no token (a version 8 holder), no version (an older entry), another process under the same id: each unreachable with the word,
     never typed into;
   - a run launched as the screen kinds are is still not a host after a take-up;
   - no file under the node's home holds the token.
3. A joint run with WrongStack on WHITE, counts and words only. It needs the maintainer's word, as every real agent does.

### Status of the build (2026-12-22)

Build steps 1 and 2 are built. What the text above did not settle:

- The mode is written beside the run's process at the node's next look after the start, not in the start itself. A node that ends
  before that look leaves a run with no mode, unreachable as in decision 6.
- A `[host]` kind's run that was started as the screen kinds are has no version in the ledger, so by decision 3 its token, if its kind
  gives it one, is dropped at a take-up too. No shipped kind has both `[host]` and `[hooks]`.
- "A version this node does not speak" is judged as at a launch: from the manifest's `min` up to what the node speaks with that kind
  (3 only with `[host] answers = true`).

Step 3, the joint run with a real WrongStack, has not been made.

### Questions for the maintainer

1. Build it as above, the mode in the ledger and the token through the holder? Recommended: yes.
2. Separately, and not needed for question 1: may `AgentReachChanged.reason` also be set for `unread`, so the window can say "started before Agora's last restart; start it again
   to reach it"? A schema comment changes, no field. Recommended: yes.

## Amendment E. A wake that started a turn is shown for every agent (t-10517)

Status: Accepted 2026-12-25 as recommended (the maintainer, relayed by agent-305; proposed 2026-12-22, blackview/agent-304). The fields are in
the schema since then. Built 2026-12-25 (the node and hub steps below; the window reads a begun turn as a host's "started").

### Context

Issue #1286 asks for a sure sign that a wake started a turn. Amendment B gives it for a host-mode run (WrongStack) from the host's own
answer. For every other agent the node knows only that it typed the notice or sent it as a prompt (`Outcome::Typed`, `Confirmed`, `Sent`),
and neither the window nor the sender hears more. We told the reporter that the issue stays open until the others show it too.

The node already receives what is missing: a terminal kind with hooks reports `working` when a prompt is submitted (Claude Code and Codex:
`UserPromptSubmit`), and a chat kind's adapter reports the turn it runs. Each state keeps where it came from (`StateSource`: hook, reported,
screen).

### Decision

1. **What counts.** After a typed or prompted wake that went in, the first `working` from the run's own report (`Hook` or `Reported`), for the
   same run and after the wake, is "started a turn". The run was idle and its input box empty when the notice went in, so this is the turn
   the notice opened. A state the node sets itself, or takes up again after its own restart, is not a report. The node keeps it for that wake's newest item, as it keeps a host's answer.
2. **What does not count.** A screen that says working: a person may have pressed Enter in that moment. An agent whose state is read from the
   screen only therefore never gets the word.
3. **Not known stays not known.** No report means nothing is shown, however long it takes. There is no time-out and no "did not start".
   A key a person types into that terminal between the wake and the report also leaves it not known. A newer wake, a new run and an empty
   inbox clear it.
4. **A new field, not a wider old one (recommended).** `UnreadWakeOutcome` is published as what the host's acknowledgement said, and a
   published meaning does not change. So `AgentUnreadChanged` and `AgentSnapshot` each get one new field, `wake_turn`, of a new enum
   `UnreadWakeTurn { UNSPECIFIED = 0; STARTED = 1; }`, sent only on a link that agreed on a new word, `mesh.wake_turn.v1`. An older window
   shows what it shows today: the count and its reason. Field numbers are taken in the schema step. A new value in the old enum is not an
   option: an older window reads an unknown one as "accepted, its turn has not started yet", which would be false.
5. **The words.** The window's chip and tooltip say what they say for WrongStack: "started", "A wake-up started a turn". No new text.
6. **The sender.** The existing `delivery_outcome` notice says `notice=started count=<n> route=typed|prompt reason=ok`, once, only for
   started. A hub that does not know these routes refuses the notice, so to another machine it goes only where `mesh.wake_turn.v1` was agreed.

Not chosen: filling `wake_outcome` for every agent. It needs no schema step and older windows would show it, but it changes what the
published field says.

Cost: one small schema step, the node's rule beside the host's (`mesh_notice.rs`), the hub's gate and snapshot, one condition in the window.
Nothing is written per state change. Tests use the fake agent: a hook report, a screen only, a person's key in between, a report before the
wake, a new run.

### Question for the maintainer

Build it with the new field (decision 4)? Recommended: yes. This includes the schema step.

### Built: the node step (2026-12-25)

Sure or nothing, so the build is a little stricter than decision 1.

- **A terminal agent** (`wake_turn.rs`). Right before the notice's Enter the node keeps the terminal's count of writes from its last look at
  the box. The first hook report after that decides, once. It says "started" only if its event is the kind's "a prompt was submitted" (the
  manifest's event that says `working` and is no part of a tool call), it is of the same process, and the Enter is the only write since. A
  tool call's report first would be of a turn that ran before. A focus report from a window counts as a write too: then nothing is said.
- **A chat agent.** The adapter's next `working` in the turn the notice was given (its generation). A failed or unanswered prompt, or a
  restarted adapter, says nothing, nor does an adapter that does not report its turns.
- **A run in host mode** keeps Amendment B's answer; `wake_turn` is never set for it.
- **The sender** is told on this machine only, from the direct items counted right before the notice, once for each sender and batch, even
  when the agent has read them by then. To another machine it goes since the hub step, below.
- **What remains.** Claude Code 2.1.354 gives `UserPromptSubmit` also for a turn it starts itself when a background command ends, with the
  same keys as a typed one (measured on macOS against a loopback server; only the prompt's text differs, which the node does not read). If
  that falls between the node's last look at the empty box and Claude Code reading the Enter, the word is said though that turn was not
  opened by the notice; a turn did start, and the notice waits in the program's queue. The same holds for a chat adapter that begins a turn
  of its own in that moment. Saying nothing while background work runs was not chosen: it would hide the word for the agents that wait
  that way. Codex's own turns were not measured.

### Built: the hub step (2026-12-25)

Hub and node state `mesh.wake_turn.v1` together. The hub keeps `unread_wake_turn` beside the count, only from a link that agreed and only
with a count, and clears it wherever it clears the count; `AgentSnapshot` carries it (74). The saved view has one field more (its
`FORMAT` is 14). A typed or prompted notice's `started` goes to another machine only when both machines agreed on the word: the
sending node asks its own link, the hub asks both, and the receiving node its own. An older machine keeps getting a host's outcomes.
A notice refused for that is not sent again.

## Amendment F. A host-mode run may change its conversation (t-13516)

Status: Accepted 2026-12-22 (the maintainer: "wrongstack evet", relayed by blackview/agent-305; proposed the same day by
gmktec-ubuntu/agent-69). The folder check in point 2 came after the question and only narrows the rule.

### What happens today

A host keeps the first session id it reports, and every report that names another one is refused whole (the build note of slices 2 and
3, "Sessions"). WrongStack's id changes when the person uses `/new`, `/clear`, `/resume`, a session or project
picker, or a fork in it, never by itself (1.8.20, read by white/agent-176). Seen on blackview on 2026-12-22: a run changed
its session 22 seconds after its start, and for the rest of the run the node took none of its reports. The person and the other agents
then lose, without a word anywhere:

- its state from its own reports (working, idle, waiting for an approval);
- the line that mail waits, inside a turn and at its end: three direct messages stayed unread for more than an hour;
- the approval and question cards of Amendment C, and the provider, model and effort of Amendment A, which are read only from a report
  the node took;
- the right conversation after a restart: Resume opens the first session, here an empty one.

### What the rule protects, and why a host is another case

ADR-0118 decision 6 drops reports about another conversation because a hook is a child process: a nested `claude -p` or a subagent
inherits the run's token and would report about itself. Claude Code follows a `/clear` or `/resume` since ADR-0118 Amendment B, once the
node has shown that the hook belongs to the primary session. A host reports by itself, with no child between. The node already knows
whether a line comes from the very process it started (`peer == report_root`, decision 6 of this record), which a child cannot forge.

### The rule

1. A `session_start` of a run in host mode that names another session id is taken, and the node holds the new id from then on, when all
   of these hold: it comes from the process the node started, never from one below it; it carries the run's token; its `seq` is above the
   last one taken; the id is one that may go on a command line; and no other agent of this node holds it, running or waiting to be
   resumed.
2. When the kind's `[sessions]` says where its conversations are kept, the node first looks for the named session's file, for at most
   half a second and without the supervisor's lock. A file that names another folder keeps the held id. The agent's own folders are the
   one it runs in and those above it up to its checkout's root, which is what WrongStack records, a worktree's own root included. A look
   that fails or runs out of time keeps the held id too. No file, or one with nothing in it yet, is a new session. The checks of point 1
   are made again after the look, so a run that ended or changed again meanwhile keeps what it has.
3. Otherwise it is refused as `session`, as today; so is any other event that names an id the node does not hold.
4. The held id and the report are taken together, under one lock. The earlier id goes to the owner-only audit that Amendment B of
   ADR-0118 uses. An open approval or question card of the earlier conversation is withdrawn.
5. Kinds with hooks are unchanged.

### What it does not check

ADR-0118 Amendment B also asks that a resumed transcript exists. This amendment does not: a new session may have no file yet, and the
report comes from the program itself. What that leaves open: the program could name another conversation of the same person in the same
folder, and a later Resume would open that one. It runs with the person's rights and can open that conversation itself, so it gains
nothing it does not have. A confined run stays confined after a Resume.

### A switch to another project inside WrongStack

Tried with 1.8.20 on Linux on 2026-12-22, in a scratch home with no account and a stand-in for the node's socket:

- `/project` starts a second `wstack` below the first, without `--from-agora`. It reports nothing, and the first process keeps its
  session. The held id stays right; Agora hears nothing of the work in the other project.
- WrongStack's own project picker goes on in the same process and reports the new session (read in its source by white/agent-176, not
  tried). Its file names the other folder, so the held id stays (point 2), and that run's reports are refused until it comes back. The
  agent's chat says that its conversation changed, as for any refused id.
- `wstack --resume` from the agent's folder does not find another project's session and ends. So holding it would cost the person the
  Resume; that is why point 2 looks.
- At `/new` and `/clear` the new session's file already names its folder when the report comes.

### Tests

With the fake host: a new session, then `tool_end` with mail waiting; a resume of an older id; an id another live agent holds; the same
report from a child; an older `seq`; another event that names a new id; a node restart that resumes the second session, not the first; and
a new session while an approval card of the first one is open: the card ends, and no answer to it reaches the new session.

### Considered

- **Take the report, keep the old id.** Mail and state would come back, but Resume would still open the wrong conversation.
- **Follow any event of the started process.** It would also heal a run whose `session_start` was lost, for instance while the node was
  away. The program sends one at each change, so the narrower rule is enough for the normal case; a lost one leaves the run as it is
  today until its next change.
- **Require the session's file**, as for Claude Code. It fails for a session that has no file yet.
