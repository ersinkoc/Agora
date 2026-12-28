# 0158. Only an agent's own processes speak on its mesh socket
Status: Accepted (option (a); the maintainer, 2026-12-05, to agent-191: "evet")
Date: 2026-12-05

Proposed 2026-12-05 by agent-113 for card t-2445 (the lead agent-191: "two sessions must never share a mesh identity"). Not to be built
until accepted: it changes who may speak on the mesh, adds an error code, and cuts off a session that uses another agent's socket.

Builds on ADR-0118 (T80: a state report is taken only from a process inside the agent's own tree), ADR-0083 (a confined agent reaches
only the sockets it is given) and the mesh transport in [`docs/specs/mesh-tools.md`](../specs/mesh-tools.md).

## Context

Each agent the node starts gets its own owner-only socket, `<node dir>/m/<agent id>.sock`. The spec says: "Whatever connects to a
socket is that agent as far as the broker is concerned, so the socket path is only given to that agent's process." The path is not
kept secret in practice, though. It is written in the agent's MCP configuration, and any process of the same user can open the socket.

On 2026-12-05 two Claude Code sessions on blackview spoke as agent-113 for hours. The second was a background fork of agent-113's Agora
session: `claude --fork-session --resume <agent-113's transcript> --mcp-config ~/.agora/worktrees/.sessions/resume-agent-113/.agora-mcp.json`.
Claude Code copies the parent's launch flags into a fork. That `--mcp-config` file names `agora mesh stdio --socket
~/.agora/m/agent-113.sock`, so the fork opened its own connection on agent-113's socket. Its process chain was `agora mesh stdio` ←
Claude Code ← systemd. It ran no process of Agora's and had no `AGORA_*` variables. Both sessions read the same inbox, the
lead's assignments reached whichever read first, and leases and task claims were made in one name for two different pieces of work.
The lead had to address "both agent-113 sessions" by hand.

The node already has the check that tells these two apart. Since T80, a state report on an agent's socket is taken only when the
process that connected (its peer credentials) is the agent's terminal process or runs below it, within `ANCESTRY_DEPTH` (64)
parents (`agora_platform::descends_from`, `Supervisor::report_root`). The rest of the mesh does not use it.

## Options

**(a) The node binds each connection on an agent's socket to that agent's process tree (recommended).** When a connection opens,
the node reads its peer process: `SO_PEERCRED` on Linux, `LOCAL_PEERPID` on macOS, the pipe's client process on Windows
(`LocalStream::peer`). The node serves it only when that process is the agent's own process or below it, by the same rule and walk
as T80. Otherwise the node answers one JSON-RPC error (-32001, data `{"code": "mesh.outside_agent"}`) and closes the connection
before any line reaches the broker. The connection sends no message, takes no lease, claims no task and never appears in presence.
The cost is one walk up the parents per connection (at most 64 reads of the process table), never per message: no hot path changes.

**(b) Allow it, but tell.** The node counts the process trees that speak as one agent and, at the second one, sends a notice to the
agent and the window. Nothing is cut off, so the confusion stays possible, only visible.

**(c) Keep today's rule** and rely on the path being given only to the agent. A fork, a copied config file or a script can still speak
as any agent of the same user.

## Decision: option (a)

1. **Who is the agent.** On every connection to `m/<agent>.sock`, before its first line is served, the node requires the peer process
   to be `Supervisor::report_root(agent)` or below it within `ANCESTRY_DEPTH`. `HookReports::check_inside` becomes one shared check that
   the reports and the connection both call. A refused connection gets `mesh.outside_agent` and is closed. A peer whose credentials
   cannot be read is refused too: the node refuses what it cannot place, as T80 does.
2. **Agents with no process root here are unchanged in this step.** That means adapter and ACP agents (`report_root` is `None`),
   whose MCP connections come from processes below the adapter process. Rooting them at their adapter process is a follow-up
   (`docs/backlog/follow-ups.md`), not part of this decision. An agent taken up from the holder after a node restart keeps its root:
   the node knows the pid of the process it took up.
3. **The bridge stops on this refusal.** `agora mesh stdio` normally reconnects with backoff when its connection ends (ADR-0075
   decision 6). On `mesh.outside_agent` it passes the error to its client and stops reconnecting, ending with a non-zero exit, so a
   refused session gets a clear refusal instead of retrying forever.
4. **The code.** `ErrorCode::MeshOutsideAgent` = `mesh.outside_agent` is added (append-only), with its row in
   [`error-codes.md`](../specs/error-codes.md) and its text in `locales/en` and `locales/tr`. It carries no parameters: the refusal
   says nothing about the agent or its process.
5. **The spec and the threat model.** mesh-tools.md's sentence becomes "only the agent's own process, or a process below it, speaks
   as that agent on its socket", and the threat model gets a row: a same-user process, a copied configuration or a forked session
   speaks as another agent → refused at connect by peer process, except agents with no process root (point 2).
6. **Tests.** A process outside the agent's tree is refused and never shows in presence; an `agora mesh stdio` started by the fake
   agent is served; the bridge stops on the refusal. Tests that speak on an agent's socket from the test process itself (in
   `crates/agora/tests`, `crates/agora-node/tests` and the adapters' tests) connect through a child of the fake agent, or run the
   agent with no terminal process, so none of them depends on an opening that real nodes do not have.

## Consequences

- A forked or copied Claude Code session, or any other process outside the agent's tree, can no longer speak as that agent. The fork
  that caused this proposal loses the mesh once its node runs the change. That is the intent: a session that needs the mesh is
  started by Agora as an agent of its own.
- An MCP server started through a wrapper that exits before the server connects is reparented and refused, the cost T80 already
  accepts. Before this is built, each shipped manifest's `[mcp]` launch chain is checked on Linux, macOS and Windows: the server must
  stay a descendant of the agent's process while it connects.
- No protocol message changes. The new error code is the only addition to `agora-protocol`.
- The change touches the mesh and agent identity, so it is a risky change and gets an independent review before it is pushed.

## Implementation notes (t-2445)

- **A terminal agent between runs is not judged yet** (agora-ac, approved by agent-191 2026-12-05, inside point 2's intent). Point 2
  leaves agents with no process root unchanged; the build keeps that for adapter and ACP agents and for an endpoint the supervisor
  does not hold, but a terminal agent the supervisor holds whose terminal is not there just now (between runs, or a kept agent
  before the node takes it up) is neither admitted nor refused: the connection waits unserved and is judged once the agent has its
  root again, or ends with the endpoint. Admitting it would let a forked session that connects during a restart in for good;
  refusing it would stop the agent's own bridge for good (agent-192's review).
- **The `[mcp]` chains, checked on 0.3.56:** Linux (blackview) and macOS: the bridge is a direct child of the agent's program
  (claude, codex, wstack); Windows: claude.exe directly, Codex three levels down (bun shim, node.exe, native codex.exe). Codex runs
  with `--no-daemon` everywhere, so no shared app-server starts an agent's MCP server.
- **Tests behind a fake-agent child:** the fake agent's `--relay`, `--relay-config` and `--relay-bridge PROGRAM`
  (`crates/agora-fake-agent/src/relay.rs`) carry a test's connections from inside the agent's tree, raw or through a real
  `agora mesh stdio`.

## Implementation notes (t-2797, step 2)

- **Adapter and ACP agents are rooted at their adapter process** (point 2's follow-up). `Supervisor::mesh_root` gives every
  connection one of three answers: the agent's process (a terminal agent's terminal process; an adapter or ACP agent's adapter
  process, the adapter program or `agora acp-bridge` the node started, by the pid the take-up holds after a node restart), not now,
  or any. An adapter agent whose process is not running just now (it ended and waits for a restart, it was stopped, or it was kept
  before its take-up) is "not now": the connection waits unserved, as a terminal agent's does between runs. Only an endpoint for an
  agent the supervisor does not hold admits any process.
- **The adapter chains, checked:** Linux (gmktec, wstack 2026.12): `wstack acp serve` starts its MCP servers as direct children on
  its first prompt (not at `session/new`: until then no connection exists to judge), so the bridge is two levels below the
  adapter process (`agora acp-bridge` → `wstack` → `agora mesh stdio`). macOS (agent-40, Homebrew opencode): `opencode acp` starts
  its MCP servers as direct children at `session/new`, depth 2 under the bridge; such a connection comes while the node's start or
  restart holds the supervisor, so it waits and is judged against the adapter's new pid. macOS (agent-67, 2026-12-09, t-5277;
  WrongStack 1.8.5 (apiVersion 0.1.10, bun 1.4.5), agora at 4a5e7d411, macOS 27.2; a scratch node with no hub, a scratch `HOME`, a
  stand-in model on 127.0.0.1): wrongstack-acp's chain is the Linux one, `agora node run` → `agora acp-bridge -- wstack acp serve` →
  `wstack acp serve` → `agora mesh stdio --socket <data>/m/agent-N.sock`, the bridge two levels below the adapter process and
  started at the first prompt (none before it). Its tool list carried the mesh tools, and one `workspace_status` call came back as
  the agent's own view (`"id":"agent-2"`, `"you":true`; with `serve --yolo` in a folder manifest, as the window, which answers the
  permission question, was not there). `agora agent stop` ended the bridge, `wstack` and `agora mesh stdio`; nothing of the chain
  was left. wstack's own per-project helpers (`wstack __wstack_daemon kanban|sage|mailbox`) outlive it by design: they leave the
  group themselves (each leads its own process group, their parent becomes launchd), are shared by later wstack runs in the project,
  start the same way from a plain `wstack` run without Agora, and hold nothing of Agora's (no mesh socket, no node pipe: their
  standard streams are `/dev/null`). Under confinement (`sandbox = worktree`) such a helper keeps the profile it was started under:
  `sandbox_check` answers sandboxed for the bridge, `wstack` and its kanban helper, which leads its own process group (the profile
  survives `setsid`). A short temp root let confined WrongStack reach its helper and finish the turn with `HOME` both inside and
  outside the temp root. A longer root reproduced the warning and no model call because the resulting Unix socket pathname was
  too long. The failed turn returned to `idle`. The compact folder name in ADR-0083 put the helper's socket at 96 bytes and the
  turn completed under the Mac's default temp root ([the controlled run](../reviews/2026-12-09-wrongstack-kanban-socket-macos.md),
  t-5285).
  Linux (2026-12-16, signed-in `agy 1.5.24`): `agy acp` starts client-provided `mcpServers` as direct children at `session/new`
  (before any prompt), placing the MCP server two levels below the adapter process (`agora acp-bridge` → `agy acp` →
  `agora mesh stdio`, the same depth and timing as `opencode-acp`), and ends the MCP child when `agy acp` exits. macOS and
  Windows are not yet measured for `antigravity-acp` (still in follow-ups).
  Windows (WHITE, 2026-12-28, t-6706; opencode 2.6.7 installed with bun, no login, a scratch node of 0.3.107 with no hub, a scratch
  `USERPROFILE`, `APPDATA`, `LOCALAPPDATA` and `XDG_*`): opencode-acp's MCP server is four levels below the adapter process, `agora
  acp-bridge -- opencode acp` → `opencode` (bun's shim) → `opencode.exe acp` → `opencode.exe serve --stdio --port 0` → `agora mesh
  stdio --socket <data>\m\agent-N.sock`, started at `session/new` as on macOS. `agora agent stop` left nothing of the chain. Its
  handshake waited 20 s on the start's held calls: opencode 2.x sends `server/discover` before `initialize` (t-16052).
- **Tests:** the fake adapter's and the fake ACP agent's `--relay-session` carry a test's connections to the socket their session's
  `mcpServers` names, from inside the adapter's tree (`crates/agora-fake-agent/src/relay.rs`).

## Implementation notes (t-15569): the handshake during a start

- **Why.** opencode 1.19.6 answers `session/new` only once each of its MCP servers has answered, or after 30 s. Its connection was not
  judged until the start had ended, and the start waited for that answer: the start took 37 s and the agent had no mesh tools (Linux,
  2026-12-26, no login, no network). wrongstack-acp starts its server at the first prompt, so it does not meet this; antigravity-acp
  starts it at `session/new`, and whether it waits for the answer is not measured.
- **Who.** The start's mark carries the adapter's process, by its pid and its start time, from its spawn until its session is open or
  given up. `Supervisor::mesh_root` then answers `Starting`, and the rule is the one above: that process or one below it. Any other
  process gets no answer during the start, as before, and is refused once the agent has its root. The peer is judged again then.
- **What.** Only `initialize`, `ping` and `tools/list` are answered, from an empty conversation and an empty broker: the list is the one
  every agent gets, nothing of the project is read, and the agent does not count as connected. When the start has ended the
  connection's own conversation begins, its run is bound, and a client that listed the tools is told `notifications/tools/list_changed`,
  so it asks for the whole list. A request for a method nobody answers, neither the conversation (`agora_mesh::mcp::METHODS`) nor the
  node (`agora/...`), is answered method not found at once: opencode 2.x asks `server/discover` before `initialize` and waited the
  whole 20 s for it (t-16052). Any other call waits for the start, at most 20 s, and is then answered `mesh.timeout`.
- **A start that fails** ends the connections made under it. A first start, a resume and the node's own restart go the same way. A
  terminal agent's start names no process, so nothing changes for one.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- "Not to be built until accepted" is stale: the ADR is Accepted (a) and built (`4ad54554e`, `dbaa79d60`).
