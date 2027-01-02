# Architecture Decision Records

One file per decision: `NNNN-short-title.md`. Statuses: `Proposed`, `Accepted`, `Superseded by NNNN`.
Accepted ADRs are never edited except to mark them superseded. To change a decision, write a new ADR.
`Proposed` ADRs are recommendations awaiting the maintainer's decision; do not build on them as final.

Template:

```
# NNNN. Title
Status: Accepted | Accepted | Superseded by NNNN
Date: YYYY-MM-DD

## Context
## Decision
## Consequences
```

| ADR | Title | Status |
| --- | --- | --- |
| 0001 | Rust for node, hub, and TUI | Accepted |
| 0002 | Hub-and-spoke topology with autonomous nodes | Accepted |
| 0003 | Project as the top-level entity; worktree per agent | Accepted |
| 0004 | Integration levels L0–L3; prefer structured state | Accepted |
| 0005 | Web-first client, Tauri desktop, TUI secondary | Accepted |
| 0006 | Schema-first, append-only protocol | Accepted |
| 0007 | Localization with Fluent; codes not text in APIs | Accepted |
| 0008 | Mesh via an MCP server injected into agents | Accepted |
| 0009 | Schema format: Protocol Buffers as the IDL | Accepted |
| 0010 | Wire encoding per surface | Accepted |
| 0011 | Transport: WebSocket over TLS first, QUIC later | Accepted |
| 0012 | Terminal emulator backend | Accepted |
| 0013 | Async runtime | Accepted |
| 0014 | Hub storage | Accepted |
| 0015 | Identity and device enrollment | Accepted |
| 0016 | License | Accepted |
| 0017 | Web client framework | Accepted |
| 0018 | Adapter registry and signing | Accepted |
| 0019 | Updates and version skew | Accepted |
| 0020 | Nodes enforce policy; approvals are signed by the user | Accepted |
| 0021 | models.dev as the model and price catalog | Accepted |
| 0022 | Performance budgets are requirements | Accepted |
| 0023 | Optional direct data path between client and node | Accepted |
| 0024 | Simplicity and visual quality are requirements | Accepted |
| 0025 | `agent.list` command for node-local control | Accepted |
| 0026 | Event acknowledgement and control/event stream frame kinds | Accepted |
| 0027 | Hub snapshot, client subscription and enrollment messages | Accepted |
| 0028 | Approval signatures: ECDSA P-256 | Accepted |
| 0029 | Command routing and terminal relay through the hub | Accepted |
| 0030 | `agent.kinds` command: which agents a node can start | Accepted |
| 0031 | Mesh messages between agents on different nodes | Accepted |
| 0032 | Machines reachable only by SSH: the hub keeps a reverse tunnel | Accepted |
| 0033 | `usage.report`: tokens and estimated cost for clients | Accepted |
| 0034 | Installing and enrolling a node on an SSH machine from the hub | Accepted |
| 0035 | `refs` on messages between nodes | Accepted |
| 0036 | Web UI stack: Tailwind CSS and Radix primitives | Accepted |
| 0037 | `git.log` command: recent commits of an agent's workspace | Accepted |
| 0038 | Chat transcript stream for agents without a terminal | Accepted |
| 0039 | A shared board for tasks, channels and leases across nodes | Accepted |
| 0040 | Shared boards in the client snapshot, and leases kept across a hub restart | Accepted |
| 0041 | User-signed grants for sensitive commands routed through the hub | Accepted |
| 0042 | Token usage read from the files an agent already writes | Accepted |
| 0043 | The terminal client: scope, order and dependencies | Accepted |
| 0044 | Installing adapters and manifests from the registry | Accepted |
| 0045 | The Windows node: terminals, a control channel and a process view | Accepted |
| 0046 | Mobile is the web client, installable as a PWA | Accepted |
| 0047 | Agent sandboxing with the operating system's own profiles | Accepted |
| 0048 | The desktop app is a thin Tauri shell around the hub's page | Accepted |
| 0049 | Team mode: users, roles and an audit trail first, Postgres only when SQLite is not enough | Accepted |
| 0050 | Windows agent confinement: a restricted token with a per-agent SID | Accepted |
| 0051 | No Web Push: ntfy and the PWA link are the push channel | Accepted |
| 0052 | Agents run in the selected directory; separate worktrees are optional | Accepted |
| 0053 | Browsing a machine's folders, and forgetting closed agents | Accepted |
| 0054 | A node that lost unacknowledged events resynchronizes instead of stalling | Accepted |
| 0055 | A resync keeps a running agent's board work | Accepted |
| 0056 | One hub; every node machine can reach the hub's panel | Accepted |
| 0057 | An agent can start and wait for other agents, with the user's approval | Accepted |
| 0058 | Show an adapter's errors and notices, and choose its model and mode | Accepted |
| 0059 | Launch options, including "do not ask" modes, chosen when an agent starts | Accepted |
| 0060 | A node keeps a session ledger and offers Resume after a restart | Accepted |
| 0061 | Trusting your devices on a machine in one step | Accepted |
| 0062 | `agora up`: one command (or one login) brings a machine back, on every OS | Accepted |
| 0063 | The terminal client on ratatui and crossterm | Accepted |
| 0064 | Workspace hygiene: shared first, worktrees cleaned, the disk never fills | Accepted |
| 0065 | Pairing: find a hub, enter a number, connected | Accepted |
| 0066 | Start an agent with its model, effort and mode, from the window and from another agent | Accepted |
| 0067 | Remote access: a screen password, Tailscale and Cloudflare Tunnel, and a phone-sized window | Accepted |
| 0068 | A customizable workspace: tiled layouts, themes and replaceable panels, in every client | Accepted |
| 0069 | A missing agent kind says why, and a trust hint names the real binary | Accepted |
| 0070 | The hub owns whether a machine is online | Accepted |
| 0071 | A diff names every changed file, even when the text is cut | Accepted |
| 0072 | A shared terminal takes the size of the smallest window looking at it | Accepted |
| 0073 | Old machines are shown as old, and can be cleaned up | Accepted |
| 0074 | A reply keeps its link to the message it answers, across machines | Accepted |
| 0075 | The node updates in place without stopping its agents | Accepted |
| 0076 | A token that can only read the hub's numbers | Accepted |
| 0077 | The Windows binary is code-signed | Accepted |
| 0078 | A confined agent gets a git configuration the node wrote | Accepted |
| 0079 | A terminal holder keeps agents alive when the node stops | Accepted |
| 0080 | The file browser does not show secret files | Accepted |
| 0081 | A replayed revocation does not undo the owner's re-trust | Accepted |
| 0082 | A confined agent cannot use the node's control socket | Accepted |
| 0083 | A confined agent reaches only the unix sockets it is given | Accepted |
| 0084 | A confined agent gets its login from a secret the node holds | Accepted |
| 0085 | Machine and hub certificates renew themselves | Accepted |
| 0086 | Any machine can be the hub: one authoritative hub with takeover | Accepted |
| 0087 | Install and update coding agents on a machine from the window | Accepted |
| 0088 | Preview an agent's local web server in the window | Accepted |
| 0089 | The chat history of a structured agent survives the node and is read in pages | Accepted |
| 0090 | A structured agent's conversation is complete: thinking, tool calls with status, plan progress, effort, cancel and usage | Accepted |
| 0091 | The plan limits of subscription agents are shown from the tools' own output | Accepted |
| 0092 | The ACP registry is a source of agent kinds | Accepted |
| 0093 | Structured (ACP) agents survive a node restart | Accepted |
| 0094 | A plain terminal shows the agent program running in it | Accepted |
| 0095 | A project has a kanban board, and a task can be dispatched to an agent | Accepted |
| 0096 | Agora offers a ready helper agent instead of a coding-agent loop of its own | Accepted |
| 0097 | Not used: PR #874 (a way for a node to tell a local key from a page's) was closed "not now" on 2026-11-22, see ADR-0041 | None |
| 0098 | Generated Git configuration belongs to the node | Accepted |
| 0099 | A spike for a native desktop client in Rust on GPUI (stage 0 accepted; replacing the Tauri shell rejected 2026-11-22) | Accepted |
| 0100 | The terminal repaint carries the program's modes and its history | Accepted |
| 0101 | A structured agent can be allowed always for its session | Accepted |
| 0102 | Red is the one danger colour; amber means only "needs you" | Accepted |
| 0103 | A window gets recent Team chat history | Accepted |
| 0104 | A kept agent keeps its conversation, usage and options across a node restart | Accepted |
| 0105 | Confined Node.js agents on Windows: keep the restricted token, fix the stdio pipe in libuv | Accepted |
| 0106 | A window is told the role of the person it signed in as | Accepted |
| 0107 | `agent.list` lists the agents a node found interrupted | Accepted |
| 0108 | Forgetting an agent in the window reaches its node, which deletes its saved conversation | Accepted |
| 0109 | Recover a cross-node task handoff after a hub restart | Accepted |
| 0110 | A prompt or decision the adapter does not take is a stable error | Accepted |
| 0111 | Adapters report where they cut text, so redaction sees every edge | Accepted |
| 0112 | An agent can see every machine and agent of its hub | Accepted |
| 0113 | Deep themes and community themes, and a theme is always data | Accepted |
| 0114 | Community plugins run sandboxed in the window and ask for what they see | Accepted |
| 0115 | A repository on a case-insensitive host is one project, whatever the case of its URL | Accepted |
| 0117 | Screen detection confirms idle, keeps blocked, and reads anchored regions and progress reports | Accepted |
| 0118 | A terminal agent can report its own state through its mesh socket | Accepted |
| 0119 | A helper started on another machine | Accepted |
| 0120 | A gallery for the community catalogs: dates, popularity and plugin screenshots | Accepted |
| 0121 | Show task handoff delivery on the project board | Accepted |
| 0122 | Skills and MCP servers shared through the hub | Accepted |
| 0123 | Every agent shows its provider, model and effort | Accepted |
| 0124 | Preserve a task claim when its receiver reattaches | Accepted |
| 0125 | Review a task before accepting it | Accepted |
| 0126 | Subtasks on the shared board | Accepted |
| 0127 | Show accepted task notices | Accepted |
| 0128 | Notify the parent agent on task acceptance | Accepted |
| 0129 | A live map of the fleet | Accepted |
| 0130 | Notify the dispatcher and project on task acceptance | Accepted |
| 0131 | An idle agent can ask for the next task | Accepted |
| 0132 | Show negotiated node capabilities in the window | Accepted |
| 0133 | Shared MCP servers can restart within an agent run | Accepted |
| 0134 | Agent accounts are configured on the node | Accepted |
| 0135 | Bound hub replay with projection checkpoints | Accepted |
| 0136 | Machines report their CPU, memory and disks | Accepted |
| 0137 | The node proves it reached its own holder by a key in the run folder | Accepted |
| 0138 | Tool steps in a chat log are coloured by their kind | Accepted |
| 0139 | A window's terminal output is paced by what it has read | Accepted |
| 0140 | Agent names are kept the same on a person's devices | Accepted |
| 0141 | Track GitHub work and approve actions from a project | Accepted |
| 0142 | Installing an agent from the window: the protocol (ADR-0087 rung 4) | Accepted |
| 0143 | GitHub actions need a signed project decision | Accepted |
| 0144 | Observe GitHub deliveries and confirm published commits | Accepted |
| 0145 | A first message for a terminal agent waits for its ready screen | Accepted |
| 0146 | Attribute unconfirmed GitHub reviews and comments | Accepted |
| 0147 | An idle agent is told when messages wait for it | Accepted |
| 0148 | People shape the board, and an agent can give a task back | Accepted |
| 0149 | Show the default subscription account on its machine | Accepted |
| 0150 | Copy a terminal agent's last reply | Accepted |
| 0151 | Per-agent namespaces for confined agents on Linux: a private /dev/shm and terminal space | Accepted |
| 0152 | Select a preview element and send feedback to an agent | Accepted |
| 0153 | A selection bridge and run-bound input for reviewed Preview feedback | Accepted |
| 0154 | Pick an agent's earlier session when starting it | Accepted |
| 0155 | A project has a leader, agents have roles, and roles start from presets | Accepted |
| 0156 | A project can show its agents the plan limits it runs on, and a task is handed on at a checkpoint | Accepted |
| 0157 | A person's project list is kept on the hub, the same on each of their devices | Accepted |
| 0158 | Only an agent's own processes speak on its mesh socket | Accepted |
| 0159 | A terminal a person types in may hold back the node's other terminals | Rejected |
| 0160 | A confined agent starts without forking the node | Accepted |
| 0161 | An agent says in one line what it is doing | Accepted |
| 0162 | On macOS a login reaches its agent by descriptor, not in the environment | Accepted |
| 0163 | The Board's cards move by dragging, and the Board has six columns | Accepted |
| 0164 | A private clipboard across devices | Accepted |
| 0165 | Match subscription accounts across machines | Proposed |
| 0166 | Self-update installed coding agents from the window | Accepted |
| 0167 | Opt-in Mesh standby for agents | Accepted |
| 0168 | A terminal agent's conversation in a Chat view, read from its own session file | Accepted |
| 0169 | Flows: the person draws how a project's work moves, and the board's writer runs it | Accepted |
| 0170 | A leader starts agents on any machine and every agent starts helpers, without asking, inside the start grant and plan limits | Accepted |
| 0171 | Make a folder or clone a repository when starting an agent | Accepted |
| 0172 | Read a project's GitHub through the machine's own `gh` login | Accepted |
| 0173 | The leader is told when a shared folder holds unleased or unpushed work too long | Accepted |
| 0174 | A machine that refuses the hub's team says so in the window | Accepted |
| 0175 | Every agent stays on the mesh: mail reaches it through its own hooks, not its screen | Accepted |
| 0176 | Three counts the window cannot see yet: a flow's use, and a folder's held work for a window that opens later | Accepted |
| 0177 | The board's limits say which limit was hit, and finished cards do not crowd out new ones | Accepted |
| 0178 | Change flow permission with confirmation on the machine | Accepted |
| 0179 | Keep the chosen conversation and launch settings across starts | Accepted |
| 0180 | Report whether a message can wake the recipient | Accepted |
| 0181 | Show the selected program and update evidence per machine | Accepted |
| 0182 | Choose a signed system prompt for an agent | Accepted |
| 0183 | Transfer terminal state at a clean holder handoff | Accepted |
| 0184 | Reuse a valid server certificate on hub restart | Accepted |
| 0185 | Project-defined specialist roles in teams and flows | Accepted |
| 0186 | Conversation coverage for terminal agents | Accepted |
| 0187 | Find the hub certificate from the desktop connection screen | Accepted |
| 0188 | Agora Wing: the product's name, and the wing | Accepted |
| 0189 | A repository transfer keeps its projects | Accepted |
| 0190 | A host protocol for terminal agents | Accepted |
| 0191 | A paused flow run ends its running check | Accepted |
| 0192 | A message to every agent | Accepted |
| 0193 | A link keeps little unsent in the kernel, so a keystroke is not held behind a preview | Accepted |
| 0194 | Previews inside the desktop app: a loopback mirror for each open forward | Accepted |
| 0195 | A reported dependency lets the next task start | Accepted |
| 0196 | A link or a browser-open from a machine's terminal opens where the person is | Accepted |
| 0197 | Agora runs agents' heavy jobs and shows what each agent uses | Accepted |
| 0198 | A web browser inside the desktop app: any address, or the person's own browser | Accepted |
| 0199 | Pasting images to agents: chat prompts and terminal panes | Accepted |
| 0200 | Needs you answers a terminal agent's question in place | Accepted |
| 0201 | Save changed terminal modes on the next tick | Accepted |
| 0202 | A keeper that answers late does not cost a machine its agents | Accepted |
| 0203 | Removing a device signs it out | Accepted |
| 0204 | Pasting from the menu and pasting images in the Linux desktop app | Accepted |
| 0205 | A machine's restart says why an agent did not come back | Accepted |
| 0206 | Tell the window which board can read a task | Proposed |
| 0208 | A new board task is made once, however often its request is sent | Accepted |
| 0209 | A conversation started in a plain folder goes on after the folder becomes a repository | Accepted |
| 0210 | A person pauses all agents before a restart, and they go on afterwards | Accepted |
| 0211 | Unread mail follows a conversation resumed after a full restart | Accepted |
| 0212 | A machine that joins another Agora starts a clean record | Accepted |
| 0213 | Claude Code may read and send agent messages without asking, when the machine's person says so | Accepted |
| 0214 | A person stops the programs an agent left running | Proposed |
| 0215 | The window names an older agent description and sets it aside | Proposed |
| 0216 | What a person is not told today for want of a field | Proposed |
| 0217 | Agents in one folder hear of each other's file changes | Proposed |
| 0218 | A side note between agents: one short line that arrives inside the other's turn | Proposed |
