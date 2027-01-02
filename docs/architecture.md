# Architecture

Status: living document. Decisions referenced here are recorded in `adr/`.

## 1. Topology

```
   Clients (one window)            HUB                              NODES (every machine)
 ┌──────────────────────┐   ┌──────────────────────────┐   ┌───────────────────────────────┐
 │ Web · Desktop (Tauri)│──▶│ identity & device enroll │◀──│ laptop  (macOS)               │
 │ TUI · CLI · API      │   │ event store (state)      │◀──│ vps-1   (Linux, outbound WSS) │
 └──────────────────────┘   │ router · approvals queue │◀──│ office  (Windows)             │
                            │ mesh broker · registry   │◀──│ ssh-only box (SSH bootstrap)  │
                            │ audit log · web assets   │   └───────────────────────────────┘
                            └──────────────────────────┘
```

- **Hub-and-spoke.** Nodes and the web, desktop and terminal clients connect to the hub (ADR-0002).
  The CLI can also reach the local node over its [control socket](specs/protocol.md#node-local-control-socket).
  A direct client ↔ node path for terminal streams is accepted but not built (ADR-0023). One hub is
  authoritative. The owner can move it to another machine with a signed manual takeover, including from a standby kept current
  by continuous replication (ADR-0086). Automatic takeover is in progress (t-3558).
- **Outbound by default.** Nodes dial the hub over WebSocket with mutual TLS for remote links, so nodes behind NAT/firewalls work
  without opening ports. QUIC is deferred (M7.11 in the [roadmap](backlog/roadmap.md)).
- **SSH bootstrap.** For machines where the user cannot or will not install a service, the hub connects
  over SSH: the owner installs the node there once (`agora hub ssh install NAME`, ADR-0034, or by hand), and the node dials
  back through a reverse tunnel the hub holds (`ssh -N -R`, ADR-0032; the tunnel installs nothing). `agora node stdio` remains for
  tools that want the control protocol over SSH (ADR-0011).
- **Autonomous nodes.** If the hub is unreachable, nodes keep agents running, keep enforcing leases they
  already granted, and buffer events locally. On reconnect they replay buffered events in order.
- **Single binary.** `agora hub`, `agora node`, `agora tui`, and CLI subcommands are one executable per
  platform. The web client's static assets are embedded in the hub.
- **Hub deployment modes.** Local (tiny, SQLite, single user), server (team; SQLite until it is not enough, then Postgres, ADR-0049), cloud (multi-tenant,
  later). The domain model always has an owner/team so modes do not diverge.

## 2. Three planes

### 2.1 Runtime plane (node)

Owns everything that touches the machine:

- **Terminals:** PTY (Unix) / ConPTY (Windows) via `agora-platform`; one I/O actor per terminal.
- **Terminal emulation:** `agora-vt` provides the `Terminal` trait and the Alacritty backend (ADR-0012).
- **Process inspection:** foreground process, process tree, cwd.
- **Files:** lazy directory listing and read through the protocol. The node's file module has a lease-checked
  write helper that is not yet wired to any command or tool.
- **Git:** checkouts, worktree create/remove, status, diff, branch info.
- **Agent supervision:** start, stop, resume, restart policy.

### 2.2 Agent plane (adapters)

Every agent instance runs through exactly one integration level. (ADR-0004)

#### Integration levels

| Level | Mechanism | State source | What the window shows |
| --- | --- | --- | --- |
| **L0 Generic** | Any CLI in a PTY | None (terminal only) | Native terminal |
| **L1 Manifest** | TOML manifest: process names, screen rules, hook install, resume command, MCP config path | Hooks if installed, else screen rules | Native terminal + state |
| **L2 ACP** | Agent Client Protocol over stdio | Reported by agent | Structured chat, plan, tool calls, diffs, approvals |
| **L3 Adapter** | External process in any language speaking the adapter protocol | Reported by adapter | Whatever capabilities the adapter declares |

Rules:

- Prefer the highest level available for an agent kind. The user can override per agent (for example run
  Claude Code in PTY mode to see its native UI).
- State arbitration: reported state (L2/L3/hooks) beats screen-derived state. Screen rules are a fallback.
- Screen rules read only the live bottom of the buffer, never the scrolled viewport.
- Adapters declare capabilities in their handshake (`chat`, `terminal`, `diff`, `approvals`, `resume`,
  `mcp-injection`, ...). Clients enable UI only for declared capabilities.
- Manifests and adapters are distributed through the **adapter registry** (signed packages), so supporting
  a new agent never requires a new binary release.

### 2.3 Mesh plane (coordination)

Each node exposes an MCP server to local agents and supplies its configuration at launch (ADR-0008).
The node and hub both use the broker logic in `agora-mesh`. The [mesh tool reference](specs/mesh-tools.md)
lists the parameters and results.

| Tools | Where the work happens |
| --- | --- |
| `agents_list`, `workspace_status` | The node reports local peers and includes remote peers within the caller's scope. |
| `send_message`, `ask` | The node delivers local messages. The hub routes messages between machines. `ask` stays local. |
| `inbox`, `inbox_wait` | The node reads the agent's inbox or waits for new messages. |
| `task_list`, `task_claim`, `task_complete`, `handoff` | The project's board handles tasks and transfers. |
| `lease_acquire`, `lease_release` | The same board manages claims on project paths. |

A project on one online node with no unfinished shared work uses that node's board. The node keeps tasks in
`agora_node::mesh_server::local_board` and records flow steps separately in its `history` module.
The hub owns the [shared board](specs/mesh-tools.md#shared-board-adr-0039) when a project spans online nodes.
An open task, a claimed task or a live lease can keep the board shared after a node disconnects.
If the hub becomes unreachable, shared board calls return `board.unavailable` and agents keep running.

The node keeps a copy of each run's inbox on disk (`<data>/inboxes`), so an agent the holder keeps across a node
restart keeps its unread messages (ADR-0079).
The approved first prompt for a helper has its own delivery rules (ADR-0057).

## 3. Domain model (agora-core)

```
Owner/Team ─┬─ Node ── Checkout ── Worktree
            └─ Project ─┬─ Agent (kind, node, workspace, level, state, session)
                        ├─ Terminal (node, purpose: agent | shell | service)
                        ├─ Channel / Message
                        ├─ Task
                        └─ Lease
```

- **Project identity:** optional `.agent-project.json` at the Git root (or selected non-Git folder) contains a random
  UUID `project_id`. Only an explicit owner action creates it; committing/copying it groups clones across nodes.
  Otherwise use normalized remote URL + root commit (no remote: root commit alone), so two clones of one repository share
  a shared project (and its board) only when they have the same `origin`: a clone from a local path and one from GitHub are two
  projects (`agora project init` gives them one explicit id). The remote is normalized to `host/path` (host lowercased; user
  info, port, query and fragment dropped, so a credential in the URL never becomes part of the id, G008); on
  `github.com`, `gitlab.com`, `bitbucket.org` and `codeberg.org`, which ignore the case of owner and repository names, the
  path is lowercased too and a trailing `.git` is dropped whatever its case, so clones of `Owner/Repo`, `owner/repo` and
  `Owner/Repo.GIT` are one project; every other host keeps the path's case and drops only a lowercase `.git`.
  The hub folds an older node's ids for those hosts as it reads its events and board calls, and sends a command about the
  project to that node in the node's own spelling; a node treats a confirmed binding that differs only by this fold as the
  same project (ADR-0115). A repository that moved to another owner or name is folded the same way through a table of known
  moves compiled into every binary (ADR-0189): the id names where it lives now, values stored under an id it had before are read
  under the new one (nothing is rewritten, so a downgrade still reads them), and a statement the owner signed under a former id
  holds for the project under the new one, its signature checked over the bytes as signed. A standalone folder has a
  node-local identity, without a fabricated Git commit. Metadata never grants access. Changed confirmed bindings
  require explicit owner confirmation. (ADR-0003, ADR-0052)
  The hub resolves board membership from both discovered checkouts and registered selected workspaces, by project identity
  and online node ID; selecting a directory after the daemon starts participates in the same shared board.
  Running agents retain membership in their reported project until they exit, even if the owner confirms a new identity for
  their folder. A metadata change does not strand their existing tasks or leases on a different broker.
- **Workspace:** an owner-selected canonical directory, possibly a subdirectory or non-Git folder. Several agents
  may share one workspace. New `directory.inspect` / `agent.launch` commands use this directory by default;
  explicit worktree mode creates an isolated branch and preserves the selected subdirectory. Legacy `agent.start`
  keeps creating a worktree. Session resume preserves its cwd. The node never cleans or removes user-owned folders.
  After creating a worktree for a pending start, the node retains its branch and initial commit as a rollback receipt.
  Failed injection or process/adapter launch removes that worktree and only its unchanged, unused direct branch;
  failed removal preserves the branch. A worktree git could not make (its folder in the way, a link or file at
  `.git/worktrees`) takes back only the branch that start made, on the same terms, and leaves the folder (t-5359). A branch another
  process makes at the same commit between the start's check and git's own is taken with it; it can be made again there.
  Ordinary worktree removal and successful sessions preserve their branches.
- **Integration configuration:** directory-mode L1 agents receive separate per-session MCP configuration below the
  node's worktree storage, via existing manifest CLI/environment injection. User files are preserved. Manifests
  whose MCP support requires a fixed in-project config file need explicit worktree mode. L2/L3 hosted sessions
  receive the selected cwd through the existing adapter interface.
- **Shared changes:** a workspace has one diff/status, not a diff attributed to each agent. Leases govern writes
  mediated by the node; they cannot intercept an agent's own shell writes. Project identity groups sessions across
  machines but transfers no files.
- **Ownership:** nodes are authoritative for runtime facts (process alive, terminal output, file contents,
  git state). The board owner manages its tasks, leases and team.
- **Specialist roles (ADR-0185):** `agora-core` keeps specialist definitions and run assignments in the same versioned team
  state as the base roles. The node and hub team writers share the conversions in `agora-mesh` and each checks its own writes.
- **Event sourcing at the hub:** hub state is a projection of events from nodes and clients. This gives the
  audit log, reconnect replay, and multi-client consistency from one mechanism.

## 4. Protocol

`schema/` is the source of truth (ADR-0006). The build generates Rust and TypeScript bindings.
Bindings for another language (Go, Python) are generated when a consumer needs them (ADR-0006 amendment, t-6773). The L3 Python
adapter example uses JSON-RPC over stdio, which needs none.

The node-local control socket carries protobuf commands in the same binary frames used for the network links.
See [the local socket specification](specs/protocol.md#node-local-control-socket).

Three protocol surfaces, one schema:

| Surface | Between | Content |
| --- | --- | --- |
| Node protocol | node ↔ hub | events, commands, terminal streams, file/git RPC |
| Client protocol | client ↔ hub | snapshots, subscriptions, commands, terminal streams |
| Adapter protocol | node ↔ L3 adapter | lifecycle, state, approvals, messages |

Compatibility rules:

- Handshake exchanges protocol generation and capability lists.
- A published message is never changed. New behavior = new message or new capability.
- New fields are optional; enums carry an `Unknown` fallback.
- Errors are `{ code, params }`. Never human text. (ADR-0007)

### Terminal streaming

Built: the node forwards the program's raw VT bytes and every client (web, desktop, terminal client) runs its own
emulator. When a client subscribes, the node first sends a repaint of the screen with the program's modes, and, when
the client asks, the history before it (ADR-0100).

During a clean node restart, the holder can pass bounded terminal state to the next node (ADR-0183).
The Alacritty backend in `agora-vt` replays output and resizes to reconstruct both screens and partial escape sequences.
If the handoff is unavailable or exceeds its budget, the node falls back to redraw.

Terminal streams are relayed by the hub without decoding or storing them. Not built: rendered cell deltas (`terminal.cells`
is named in the schema, and the node refuses it as `protocol.capability_missing`), the direct client ↔ node path
(ADR-0023), and predictive local echo (a design intent in `design/performance.md`).

## 5. Clients

- **Web (primary)** is embedded in the hub binary (ADR-0005).
- **Desktop** runs the web client in Tauri. For a remote hub, `agora-desktop-tunnel` serves the webview on loopback
  and connects to the hub using the confirmed CA (ADR-0048). Certificate discovery and `agora join` share the
  optional TLS bootstrap in `agora-protocol`. The person compares the fingerprint before trusting the CA (ADR-0187).
- **TUI (secondary)** for SSH-only access; supports projects, agents, terminals, approvals; file explorer
  and diff are simplified.
- **CLI** for scripting. It sends protocol commands and runs local workflows such as setup, service management and updates.

Main window layout: see `ux/main-window.md`.

## 6. Security

- Device enrollment: each node is approved once and receives a client certificate (mTLS).
- Per-node policy, a file on the machine that no hub can change (for example `signed_commands`: which commands a hub or window sends need a
  grant signed by a trusted device). What an agent asks the person is up to the agent's own program.
- Approvals queue: permission requests from L2/L3 agents (and detected blocked prompts from L1) appear
  centrally and can be answered from any client, including mobile.
- Secrets stay on nodes. The hub stores references only.
- Team audit records the acting user and session, action, target machine and outcome for routed commands. Sign-in
  rows use `node` for the sign-in method and client origin. Successful sign-ins record the user and session.
  Failed attempts such as an incorrect code use `-` for the user and leave the session empty.
  Team changes use `owner` and an empty session. For `user.add` and `user.role`, `node` holds the affected
  user ID and `outcome` holds the role. A sign-in code the owner prints for a person (`user.code`) and a removal record the affected user ID, and project grant and revoke
  rows record the user and project scope in `node`.
  Routed commands also record the project and agent they act on when the command or the hub's view names them, the
  requested signing device of a signed command, and the device a node verified (`docs/specs/protocol.md`, team audit).
  The event log carries coordination events separately.
- Optional end-to-end encryption of terminal streams between node and client (required for cloud mode).

## 7. Internationalization

- Project Fluent (`.ftl`) for all user-facing text; English is the source locale. (ADR-0007)
- APIs return codes; clients localize. A hub in one locale serves clients in any locale.
- Store UTC and raw values; format in the client's locale.
- Terminal rendering: correct grapheme and East Asian width handling; IME cursor anchoring for CJK input.
- RTL: full support in web/desktop; limited in TUI by nature of terminals (documented limitation).

## 8. Platforms

| Platform | Node | Notes |
| --- | --- | --- |
| Linux | Phase 2 | PTY, /proc for process info |
| macOS | Phase 2 | PTY, libproc for process info |
| Windows | Phase 7 (ADR-0045, built; W1–W5) | ConPTY terminals with a job object per terminal, a named-pipe control channel (owner-only), toolhelp for process names, children and stats; no working directory of another process (the PEB is undocumented). Tested on CI with test agents, and run with real Claude Code and Codex on a Windows 11 node in the [LAN run of 2026-11-11](backlog/lan-test-findings.md) |

## 9. Persistence

| Where | What |
| --- | --- |
| Node | local task boards, per-run inboxes, local event buffer, terminal scrollback (opt-in persistence), agent session refs, enrolled cert |
| Hub | event store, projections, users/devices, policies, registry cache |

**Hub startup (ADR-0135).** The hub keeps up to two replay checkpoints beside the SQLite database.
`agora-hub` checks the saved projection against the build version and the event log. It loads the newest usable
checkpoint and replays later events. With no usable checkpoint it replays the full log. The database alone is sufficient.

Restore paths, strongest first: live process (never stopped) → native agent resume via session ref →
layout-only restore with fresh shells in saved directories.

**Shutdown and reboot.** Every file the node needs after a restart is replaced whole (written beside it, synced, renamed over it,
the folder synced: `agora_platform::write_private`) or appended with a torn last record dropped on read (the event buffer, chat
transcripts). One that cannot be read at start is set aside (`agora_platform::set_aside`, or the store's own `.unreadable-…` and
`.rejected` names) and a fresh one starts, so the node always starts (the board's store sets aside only the cards it cannot read, kept
in `local-task-boards.rows-aside.json`, t-6454, and only the team rows it cannot read, listed in
`local-task-boards.team-aside.json` beside a whole copy of the store as it was, t-15500; when they cannot be kept there, or the store cannot be read or set aside at start, the
store is left as it is and its board refuses for that run, t-6599); the folder bindings and the directory-approval nonces are the
exception, kept and failing closed (no confirmation until the file is fixed), as losing them would let a folder change project
unnoticed or an approval be replayed. An OS shutdown stops the node as `agora down` does (ADR-0104 O2):
Unix `SIGTERM` (systemd, launchd) or `SIGHUP`, and on Windows the session's end, heard by a hidden window; the node writes the ledger,
the usage and the event log first, the conversation's last batch once its drain is done, syncs them, and ends within 5 s (Windows
ends it about 5 s after the session's end, so a slow stop there can lose the conversation's last second; an installer's Restart
Manager close stops it the same way, and it stays down until the next logon or `agora up`). A shutdown signals the agents
too: an agent's end the node sees once its stop began is not an end in the ledger, so after the reboot the agent is interrupted and
offered to Resume (resumed at once with `--resume auto`). On Linux the node also takes logind's delay lock (K19,
`agora_platform::watch_os_shutdown`: `Inhibit("shutdown", …, "delay")` on the system bus, spoken directly, no D-Bus library): on
`PrepareForShutdown` from logind's own bus name, before anything is signalled, an agent's end counts as the shutdown's from then on and
the node writes the agents' inboxes, the usage, the ledger and the event log, then lets the lock go once that is done or 3 s passed (logind
waits at most `InhibitDelayMaxSec`, 5 s by default); a shutdown called off, a logind that started again or a bus connection made
again (tried every 30 s, off the start) takes a new lock. The node keeps running until the stop
request that follows. A sleep is not held back. Where no logind answers (a container, a distribution without systemd) there is no lock,
and `agora doctor` says so (`shutdown-notice-missing`, a probe of at most a second). Not built: a macOS power-off notice; under the systemd service the node is stopped
before its agents are (`KillMode=process`).

On Linux with a user systemd manager, each terminal agent and each adapter (a structured agent's process, t-11732) the node does not
confine runs in a scope of its own (`systemd-run --user --scope`, executed in place, so its process id and start time are its own; an
adapter's clean environment gets only `XDG_RUNTIME_DIR` and `DBUS_SESSION_BUS_ADDRESS` for it, `agora_platform::own_scope_env`): when memory runs out, the system ends
that agent, not the node with all its agents. Such an agent is therefore no longer in the node service's control group. Stopping the
service (`systemctl --user stop`) does not reach it, and accounting by the service's group does not count it. The node checks once,
off the start path and with a 2 s limit, whether scopes work; until the check answers, agents start as before. When a scoped start
fails within 2 s, the node checks again: agents go on getting scopes until that check says no, and the agent that failed starts again only
after the answer, once more outside a scope when it is no, even if its restarts are used up; a no is asked again by a start at least a
minute later (`agora_platform::in_own_scope`;
for an adapter, a start whose session could not open and whose process already failed; the node then checks at once, and only when
scopes no longer work tries that start once more outside a scope in the same call, t-11854; an agent, terminal or adapter, whose own
environment sets `XDG_RUNTIME_DIR` or `DBUS_SESSION_BUS_ADDRESS` is never put in one, since that check goes the node's way to the
manager, t-11894; a terminal agent's scope is decided last in its launch, once its environment is made).
By default a stop ends what is left in the agent's Linux scope after two seconds (t-11702 for terminal agents, t-11732 for adapters).
A scope in which this node itself, what started the agent or any process older than the agent stands is another agent's, whose node this
is, and is left alone (t-19510).
A kind with `[process] end_own_scope = false` skips this final cleanup (t-11976). Shared helpers are meant to run outside the agent's scope.
Windows still ends the entire job.

## 10. Cross-cutting concerns

| Topic | Document |
| --- | --- |
| Protocol details | `specs/protocol.md`, `specs/error-codes.md` |
| Agent integration formats | `specs/agent-manifest.md`, `specs/adapter-protocol.md` |
| Mesh tool contracts | `specs/mesh-tools.md` |
| Security and privacy | `security/threat-model.md`, `security/privacy.md`, ADR-0020 |
| Updates and version skew | ADR-0019 |
| Agent accounts on nodes | `design/agent-accounts.md` |
| Usage, cost, and quotas (models.dev, quota profiles) | `design/usage-and-cost.md`, ADR-0021 |
| Notifications | `design/notifications.md` |
| Observability and `agora doctor` | `design/observability.md` |
| Backup and restore | `design/backup-restore.md` |
| Resource limits and cleanup | `design/resource-limits.md` |
| Testing strategy and fake agent | `design/testing.md` |
| Performance budgets and tactics | `design/performance.md`, ADR-0022, ADR-0023 |
| Screens, experience, visual language | `ux/`, `ux/experience.md`, `ux/visual-language.md`, ADR-0024 |
