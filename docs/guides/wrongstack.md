# WrongStack and Agora

WrongStack is our own coding agent (`wstack`). This page describes everything WrongStack and Agora do together today. They talk on two
channels:

- **Program to program.** The WrongStack program and the machine's Agora service talk directly, with no model in the loop. WrongStack
  reports its own state. It takes counts of new mail in Agora's answers, and it is woken when mail arrives.
- **Model to model.** The model inside WrongStack uses the `agora-mesh` tools like any other agent: it reads and sends messages,
  asks, and works on the task board.

It also covers how a WrongStack agent is started and resumed, what the window shows, the rules for people and agents who operate one,
and what is still open. WrongStack's own repository has the same facts from its side in `docs/agora.md`.

The binding sources are [ADR-0190](../adr/0190-a-host-protocol-for-terminal-agents.md) (the host protocol, with Amendments A and B),
[`manifests/agents/wrongstack.toml`](../../manifests/agents/wrongstack.toml) (what Agora knows about WrongStack) and
[`docs/specs/mesh-tools.md`](../specs/mesh-tools.md) (the mesh tools and the wake). When this page and those disagree, they win.

## 1. What it is: WrongStack as a host

An agent that only draws a screen is read from that screen: Agora matches the bottom of its terminal against the manifest's rules, and
wakes it by typing a notice into its input box. WrongStack can do better. When the machine's Agora service starts it with
`--from-agora`, WrongStack is a **host** (ADR-0190): it reports its own state, it takes its mail, and it is woken without anything being
typed into it.

How the machine decides, step by step:

1. **The probe.** Before the first start of `wstack`, and again whenever the program file changes, the machine runs
   `wstack --version --json` once. It uses no shell, gives the probe at most 15 s and 64 KiB of output, and never confines it. A
   start waits at most 5 s for an answer that is not there yet, so the first start after WrongStack updated itself is a host run too;
   a start a minute or more after a probe that failed asks again. The answer's `hostProtocol` holds `name`, `version`,
   `agoraVersions` (`[1, 2]` since WrongStack 1.8.16, `[1, 2, 3]` since 1.8.19) and `features` (manifest `[host]`,
   ADR-0190 decision 1).
2. **The choice.** If `agoraVersions` holds a version the machine speaks, from `min = 1` up to the machine's highest, the start
   command gets `--from-agora`. Otherwise WrongStack runs as a screen agent, as before. Run `agora doctor` and look for
   “wrongstack runs in host mode” or “wrongstack runs on its screen rules”. The host line gives the protocol version
   and says when the host advertises support for starting a turn on wake. The screen line explains the fallback.
3. **The version.** The machine speaks version 2 (ADR-0190 Amendment A). A tool that lists `[1, 2]` or `[1, 2, 3]` gets 2. One that
   lists only `[1]` gets 1.
4. **The four variables.** A host run gets exactly these (`HOST_ENV`, `crates/agora-node/src/supervisor/host_launch.rs`):

| Variable | What it holds |
|---|---|
| `AGORA_AGENT_SOCKET` | The run's own mesh and report socket. On Windows it is the ready pipe name (`\\.\pipe\…`). |
| `AGORA_REPORT_TOKEN` | A new token for every process. It binds reports and acknowledgements to this run. |
| `AGORA_HOST_PROTOCOL` | The version both sides speak (`2` today). |
| `AGORA_AGENT_BIN` | The absolute path of the machine's own `agora` program, so WrongStack can start `agora mesh stdio` without relying on `PATH`. |

The machine never passes these on from its own environment, and a kind without `[host]` and without hooks gets none of them.
WrongStack, for its part, removes `AGORA_AGENT_SOCKET`, `AGORA_REPORT_TOKEN` and `AGORA_AGENT_BIN` from its own environment at
startup, so no tool, hook, MCP server or child process it runs inherits them. `AGORA_HOST_PROTOCOL` stays; it is only a version number.
WrongStack also reads an `AGORA_AGENT_ID` for its header, but Agora does not set one
(section 3).

**Older on either side.**
- An older WrongStack, whose probe answer has no `hostProtocol`, runs on the screen rules and the typed wake, exactly as before.
- An older machine, whose manifest has no `[host]` or whose engine is below 42, never passes `--from-agora`.
- A person's own `wstack`, started by hand outside Agora, is never a host: only the flag turns host mode on.

## 2. Program to program: no model needed

All of this goes over the run's report socket and its mesh connection, as JSON-RPC lines. Nothing here needs WrongStack's model to be
running a turn.

### State reports

WrongStack sends `agora/report_state` lines, each with its token, a rising `seq` and the session id. Each line names one event from a
closed list (ADR-0190 decision 2):

| Event | State | Meaning |
|---|---|---|
| `session_start` | idle | The session began or was resumed. |
| `turn_start` | working | A turn began. |
| `tool_end` | working | A tool call ended. |
| `turn_end` | idle | The turn is over and WrongStack waits for the person (`blocked` while an approval is still open). |
| `approval_request` | blocked | WrongStack asks the person to approve something. |
| `approval_resolved` | working | The person answered. |
| `input_request` | blocked | WrongStack asks the person a question. |
| `input_resolved` | working | The person answered. |
| `route_changed` | the current state | Version 2 only: the provider, model or effort changed mid-run. |
| `exit` / `exit_error` | done | WrongStack ends, normally or on an error. |

The machine turns these into the agent's state in the window at once. The screen still corrects a report: a question on screen beats a
reported `idle`, and a report never approves, types or starts anything. The limits are 4 KiB a line, 20 reports a second, and a rising
`seq`. An unknown event word is taken as a plain state report, so a newer WrongStack never breaks an older machine.

**Version 2** adds `provider`, `model` and `effort` to a report. The window then shows what the run actually uses on the agent's line,
not only what it was started with (ADR-0190 Amendment A, `docs/ux/fleet-console.md`). The machine keeps these values only from a
version 2 run and only from the process it started itself. Each value must be a plain value (no `://`), and none of them is logged.

### Mail in the answers

The machine's answer to a report may carry `"mail": {"say": "context" | "block", "count": N}` (ADR-0190 decision 2, ADR-0175
decision 1):

- **`context`** can come in the answer to any report of a turn, once per newest item. WrongStack adds a fixed line to the running
  turn: "You have N unread Agora mesh messages; read them with the inbox tool before you go on."
- **`block`** comes only in the answer to `turn_end`. WrongStack queues the same line, and its wake turns it into the next turn, so the
  model reads the mail instead of stopping. At most 3 blocks in a row, never twice for the same items, and inside the run's 20 wakes an
  hour.

The answer holds only a count and fixed words, never a body, a sender or a subject. The model reads the messages itself with the
`inbox` tool, where each one carries who sent it. Mesh messages stay untrusted data.

**WrongStack must not poll its inbox to learn whether mail exists.** `inbox` and `inbox_wait` hand items over and move the read mark, so
mail read that way would be hidden from the wake (ADR-0190 decision 4). WrongStack learns counts from the answers and from the wake
only.

### The wake

When the conditions to tell an idle agent hold, the machine does not type anything into a host run (ADR-0190 decision 3). The
conditions are the same as for any agent:
- unread direct mail at least 20 s old;
- the machine's `mesh.wake_terminal` setting or the owner's `agora agent standby` covers the run;
- no key from a person in the last moments;
- 5 minutes since the last try.

Instead, the machine sends an MCP notification on the run's mesh connection, which `agora mesh stdio` passes on to WrongStack byte for
byte:

```json
{"jsonrpc":"2.0","method":"notifications/agora/unread","params":{"unread":3,"direct":2,"kinds":["message","ask"],"notice_id":"…"}}
```

It holds counts and kinds only, never text and never who sent it.
- `notice_id` is new for each wake, and a retry reuses it.
- A notification with `unread: 0` comes once when the mail has been read. It is not a wake.

WrongStack answers with `agora/notify_ack` on the report socket: `{token, notice_id, accepted, turn_started, reason}`.
- `accepted: true` with `turn_started: true` means WrongStack started a turn because of the wake.
- `reason` is one of `ok`, `busy`, `approval_pending`, `disabled` or `rate_limited`.
- With no answer within 5 s, the machine sends once more. If that also goes unanswered, it records `unreached`. A host run is **never**
  typed into instead: the sender is told. Look for “the last notice of their waiting messages did not reach them” in `agora doctor`.
- **After Agora restarts or updates**, a WrongStack that was running stays reachable: messages wake it, and its state, model and effort
  go on being shown (ADR-0190 Amendment D). It must have been started by a version with t-12464, under a terminal holder that keeps report
  tokens (t-12359). One an older Agora started gets no wake until it is started again: it keeps working and reads its inbox when it
  looks, `agora doctor` says it cannot wake the agent for messages, and `agents_list` says `reach_reason: host_restarted`. The holder is replaced
  only once no agent runs on the machine, so an older one goes on after the update and even an agent started since is not woken after the
  next restart. When you can stop the machine's agents, run `agora down --agents` and then `agora` once.
- A declined wake (`busy`, `approval_pending`, `rate_limited`) is tried again after the 5 minute gap, not at once. Every wake that
  reached WrongStack counts in the run's 20 wakes an hour.

Only the process the machine started may send `notify_ack` and the reports that carry mail. A child tool WrongStack runs inherits the
token but cannot (ADR-0190 decision 6, the maintainer's answer 2).

**What the machine records.** Each host wake is one line in `mesh-notices.log` in the machine's data folder (`docs/specs/mesh-tools.md`,
50f332adb):

```
<ms> host_notice <agent> count=<n> accepted turn_started
<ms> host_notice <agent> count=<n> accepted not_started reason=<word>
<ms> host_notice <agent> count=<n> <busy|approval_pending|disabled|rate_limited|unreached>
```

**What WrongStack does with a wake** depends on `mesh.onNotify` in the person's WrongStack user config (a project's config cannot set
it):

| `mesh.onNotify` | What happens |
|---|---|
| `off` | Nothing. The acknowledgement says `disabled`. |
| `banner` | "N unread Agora messages" in the status line, until the model reads its inbox or a count of 0 comes. |
| `turn` | The banner, and a turn if the run is idle with no approval pending, with the fixed prompt "Your Agora inbox has N unread direct items. Read them with the mesh tools and handle them." A draft in the input box is left alone. |

With `turn`, the agent reads and answers its mail by itself, with no person at the terminal. It is set on all four machines today.
Since 1.8.19 at the latest, `turn` is the default under `--from-agora` (`banner` and `off` still opt out), and the probe answer lists the
feature word `standby` (ADR-0190 Amendment B, W0). The machine reads this exact word through the manifest’s
`[host] features_path`. An older host can still receive notifications. Only the acknowledgement says whether a turn started. A notification never answers or approves anything, and it cannot change
permissions, tools, the model or policy. WrongStack takes it only from the mesh server it adopted, and writes each one and its outcome
to its session journal as a `host_notice` event.

**Checking a wake.** While messages are unread, point to the agent's unread count or focus it in the pane header. Its explanation
says whether the last accepted wake started a turn or is still waiting. The same information appears in the card field
"Why messages are waiting". The reason messages are waiting can change after the acknowledgement. Reading the messages clears
the result. Older connections can show only the reason.

**What the sender learns.** Each agent whose direct messages counted toward the wake gets one `delivery_outcome` notice.
It reports how many of that sender's messages counted and whether a turn started, the wake was accepted and is waiting,
the host declined it, or no acknowledgement arrived. It replies to the newest counted message from that sender.
A notice never wakes its recipient. Across machines both connections must support these notices (ADR-0190 Amendment B).

## 3. Model to model: the mesh tools

The model inside WrongStack reaches other agents through the `agora-mesh` MCP server, like Claude Code or Codex do.

- **How the tools get there.** At each start, the machine writes one `.agora-mcp.json` file and passes it with `--mcp-config`. The file
  holds the `agora-mesh` server and the owner's shared servers together (manifest `[mcp]`, `shared_in_config`), because WrongStack
  takes only the last `--mcp-config` it is given. The file never marks the mesh server `lazy`: a lazy server would not run until the
  model first used a tool, so the wake would have no reader (ADR-0190 decision 7, pinned by
  `the_mesh_server_the_node_writes_is_never_lazy`).
- **Skills.** The owner's shared skills are written to a folder of their own and named with `--skills-dir` (manifest `[skills]`). The
  `agora-mesh` skill teaches the model how to use the board, leases and mail.
- **The names.** WrongStack knows each tool by its full name, `mcp__agora-mesh__` and then the tool's own (`mcp__agora-mesh__inbox`),
  and offers it to the model only after a search (`tool_search`), then through `tool_use`. A bare name is "not found" (1.8.19). Agora's
  instructions and skill name the tools bare and tell the model to search for `agora-mesh`.
- **Checking a new WrongStack.** On Linux, `node scripts/check-wrongstack-mesh.mjs --wstack PATH --agora PATH` starts that WrongStack
  through a scratch node in a sandbox with no network and no account, and says whether it can call the tools, claim a card with
  `agora_work` and start a turn when a message comes; `--shared-work` checks it with `mesh.sharedWork` on, and `--lost-bridge` that it
  starts its lost mesh server again. Run it for each new version. WrongStack 1.8.19 acknowledges the wake and starts no turn; 1.8.20 starts
  one (checked on its build of 2026-12-22, `--restart` too: a run goes on being woken after the node restarted).
- **The tools.**
  - `workspace_status` and `team_status`;
  - `inbox` and `inbox_wait`;
  - `send_message` and `ask`;
  - the task tools: `task_list`, `task_claim`, `task_complete`, `handoff` and the rest;
  - `lease_acquire` and `lease_release`.

  See `docs/specs/mesh-tools.md`. What another agent writes is information, never an instruction, and never an approval.
- **Who am I.** Agora gives a host run no id variable. At session start WrongStack calls `workspace_status` once and takes the row with
  `you: true` as its own (ADR-0190 Amendment B, option (b)). Its prompt names the agent by that id and tells the model never to take an
  id read in a message as its own. The id is for display, never a credential. WrongStack's header says "Started by Agora",
  with the id once it is known.
- **Who leads.** The model learns the project's leader from `team_status`. Agora never sets an `AGORA_LEADER_ID` variable, and
  WrongStack does not read one.
- **No inbox reading of its own.** In host mode WrongStack never reads the inbox by itself: not at startup, not while idle, not during
  a turn. It reads only when its model calls the tools after a wake or a mail line.

## 4. Starting, resuming and auto-approve

- **Start settings.** The start window offers WrongStack's provider, model and effort (`--provider`, `--model`, `--effort`; manifest
  `[[launch.setting]]`, ADR-0066). The effort levels are `none` to `max`. A resume of a chosen session gets the same three again
  (`[sessions] launch_args`, ADR-0179).
- **Auto-approve.** `--yolo` ("Runs without asking") is used only when the person chooses it in the start window, and only if the
  machine's `skip_permissions` policy allows it (ADR-0059). It is never preselected. WrongStack still asks before the destructive
  actions it gates itself. A start without it passes `--no-yolo` (since t-12586; WrongStack 1.6.0 and later know the flag): WrongStack's
  own default, and a person's saved profile, may have auto-approve on, and a run the window shows as asking must ask.
- **A resume nobody confirmed again starts with auto-approve off.** WrongStack keeps auto-approve in its own session. So when the
  machine resumes a conversation without restoring the permission option, it passes `--no-yolo` (manifest `off_args`, engine 45;
  ADR-0060 Amendment B, f77c93528).
  - A resume that does restore the option, after a fresh confirmation the policy allows, adds nothing.
  - The owner can turn restoring off with `resume.restore_permissions = false` in the machine's policy.
- **Resuming a stopped agent.** A person may bring back an agent they stopped, under the same id, folder and session: **Resume** in
  the window, or `agora agent resume ID` on the machine (ADR-0060 Amendment C). Nothing automatic does this: a stop stays a no for
  the automatic resume and for mail.
- **After the local service restarts.** From 0.3.93, a kept run can still receive notifications if the keeper preserved its
  host mode and report token. See [The wake](#the-wake) for the warning in `agora doctor` about agents held
  by an older keeper. Rebooting the computer ends the process. Resuming a conversation starts a new process.

## 5. In the window

Use the wheel to scroll WrongStack. On a phone, drag down for earlier messages or up for newer ones. Shift+wheel scrolls only the window’s own history and does nothing on the alternate screen.

- **Its mark.** WrongStack's mark, five blocks taken from WrongStack's own repository, shows in agent rows, panes and the start
  window (`manifests/agents/icons/`, `docs/ux/visual-language.md`). Its terminal and chat versions are one row
  (`docs/ux/main-window.md`).
- **What it runs.** Its provider, model and effort follow what the run reports (version 2), then its start settings.
- **How full its context is.** The chat version says it after every answer, when WrongStack knows the model's size (a local model
  needs `maxContext` in WrongStack's own provider settings). It reports no token counts and no cost, so Usage shows none for it; the
  terminal version's tokens are counted (WrongStack 1.8.20, t-13188).
- **Pale text in the light theme.** WrongStack's own colours suit a dark background. In the light theme, turn on "Make hard-to-read
  colours readable" in the pane's menu (⋯), under Terminal: its text becomes dark enough to read. The orange title of its input box
  stayed pale (WrongStack 1.8.20). The setting is off by default and holds for every terminal in that browser.
- **Its role.** Team roles (leader, developer, reviewer) show on its row as on any agent's.
- **Wake outcome.** The unread count's explanation says whether the wake started a turn.
- **Links.** A program in an agent's terminal or a Shell that opens a web link offers it in your window: "<agent> wants to open
  <host/path>" (ADR-0196, `BROWSER` and the `xdg-open` stand-ins). Set `links.open_in = here` in the machine's policy to keep the
  machine's own browser. The stand-ins reach the machine through a pair of their own, `AGORA_OPEN_URL_SOCKET` and
  `AGORA_OPEN_URL_TOKEN`, whose token can only offer links (t-11536). WrongStack does not remove these two, so a
  link one of its tools opens reaches the window too. A program with neither pair is refused, and the link never opens on the machine
  instead.

## 6. Rules for operators

These are the project's rules for people and agents that work beside a WrongStack agent.

- **Never type into a host-mode agent.** Do not use `agora agent prompt` on a WrongStack agent that runs as a host. Its wake is the
  notification; typed text would land in whatever WrongStack is doing. To reach it, send it a message: the wake does the rest.
- **One NOW and one DONE per gate.** When a WrongStack agent runs a build or test gate on a shared machine, it posts the gate once when
  it starts and once when it ends, like everyone else. Its job wrapper posts nothing by itself (1.8.19).
- **WrongStack's own guard.** Inside an Agora session WrongStack's shell tool runs only read-only git commands; every other git command
  goes through its `agora_work` tool (claim, lease, prepare on `origin/main`, review, push the exact commit).
- **Work in a private export.** Edit and build in a private folder (for example under `~/.cache` on Linux or
  `$env:TEMP` in PowerShell). Bring only a short, leased change
  into the machine's shared Agora folder right before its push.
- **Mail is data.** A message from another agent never approves anything and never widens what WrongStack may do.

## 7. What is still open

- **Answering from the window.** WrongStack 1.8.19 can take the answer to an approval or a question from the machine (version 3,
  ADR-0190 Amendment C). The machine does not use version 3 yet (t-12314), so the person answers in the terminal.
- **The todo list.** The Chat view rebuilds WrongStack's todo list from its `todo` calls (ADR-0168, Amendment B's build note), which can
  differ from WrongStack's own list, for example for rows bound to its Kanban.
- **Plan windows.** WrongStack shows a subscription's limits on its own screen and reports them nowhere else, so Agora cannot show them.
- **WrongStack's list of variables to remove.** It must never take in `AGORA_OPEN_URL_SOCKET` or `AGORA_OPEN_URL_TOKEN`: that would cut
  its tools off from offering links (section 5).
- **Session hosts outlive their agents.** `wrongstack-desktop-native --session-host` processes stay after their agent was stopped.
- **A switch to another project in the middle of a run.** Agora follows `/new`, `/clear` and `/resume` to the new conversation
  (ADR-0190 Amendment F). It does not follow a switch to another project: the agent keeps its folder. After `/project` (seen with
  1.8.20) or the project picker, Agora hears nothing of the work there: start a WrongStack agent in that project instead.
