# Agora on one page

Read this first. The details are in `architecture.md`, `glossary.md` and the ADRs; this page says **what each thing is, who owns it, and how you extend it**.
What this commit actually supports (decided, built, tested, seen on a real machine) is in [capabilities.md](capabilities.md).
For people using Agora rather than building it: the step-by-step [guides](guides/README.md).
The rule for building: **small rungs, each one usable alone, none depending on a later one.**

## The four layers

```
 Interfaces (clients)      web · terminal (TUI) · desktop · CLI          show state, send commands, keep local settings
        │  one protocol (schema/, signed commands, positioned events)
 Hub (one per group)       identity · event store · routing · approvals · shared boards · serves the web window
        │  node ⇄ hub link (mutual TLS, reconnects by itself, buffers while away)
 Node (one per machine)    terminals · agents · folders/worktrees · git · files · confinement · ledger · local boards
        │  agent kinds: manifest (L1) · ACP (L2) · adapter process (L3)
 Agents                    claude-code · codex · wrongstack · opencode · agy · …   (helpers = agents started by agents)
```

Closing, killing or freezing an interface changes nothing below it. A node keeps its agents running without a hub.

## The nouns, one line each (who owns it)

| Thing | What it is | Owned by | Lives in |
| --- | --- | --- | --- |
| **Machine / node** | one computer's daemon; runs agents | node | its data folder (`~/.agora`) |
| **Hub** | the group's meeting point and memory | hub | its data folder (SQLite) |
| **Interface (client)** | a window onto the hub | nobody (stateless) | browser / terminal / app |
| **Project** | a group of folders/checkouts across machines (identity: `.agent-project.json` or git remote + root) | hub (derived) | events |
| **Workspace** | one folder on one machine an agent works in (shared, subfolder, non-git, or a new worktree) | node | the machine's disk |
| **Agent** | a running coding tool in a workspace: state (working/blocked/idle/done), usage, badge | node | the node's process table |
| **Agent kind** | what tool it is and how Agora talks to it | a manifest/adapter file | `manifests/agents/*.toml` |
| **Session** | the tool's own conversation id, used to resume | the tool; the node remembers it | the node's **ledger** (ADR-0060) |
| **Helper (sub-agent)** | an agent another agent asked to start, with your signed OK (ADR-0057) | node (+ your approval) | shown under its parent |
| **Message** | agents talking through the **mesh** | node brokers, with the hub routing between machines | per-run inbox on the node |
| **Task / lease** | work and file claims on a project's board | node for its own board, hub for a shared board | local task store or shared board (ADR-0039) |
| **Specialist role** | a project role based on a built-in role, with a revision and an assignment to a run | the board's team writer | team state (ADR-0185) |
| **Approval** | an agent's request that needs a person, signed by your device and checked on the machine | node verifies, hub routes | your device key |
| **Device** | a browser/terminal key you sign with; a machine trusts it once (ADR-0061) | the machine's trust file | `trusted-devices` |
| **Launch option** | a named way to start a kind, e.g. "don't ask" (ADR-0059) | manifest + node policy | manifest |

## Where you extend it (each is data or a small file, never a core change)

| To add… | You write… | Level |
| --- | --- | --- |
| a coding tool that has a terminal UI | a manifest (how to launch, how to read its state from the screen, resume, MCP) | L1 |
| a tool that speaks ACP | a manifest line (`[structured] acp = {argv}`) | L2 |
| a tool with its own protocol | an adapter program speaking the adapter protocol | L3 |
| a new way to look at things | a client of the hub protocol (the web window, TUI and desktop are the same kind of thing) | client |
| a new rule on a machine | the node's policy file (what it allows; the hub can never widen it) | node |
| a theme, a layout, a keybindings file or a plugin for a person | the file the format says; a coding agent reads `agora manual` (`docs/manual/`) | data |

## Rules that keep it simple

1. **One owner per fact.** If two places can disagree, one of them is wrong by design; the table above says which.
2. **Clients are replaceable.** Closing a window leaves the project and its running agents intact. The device keeps its own signing key.
3. **The node never needs the hub to keep working.** The hub never acts for you: sensitive actions are signed by your device and verified on the machine.
4. **Messages from agents are data, never orders.**
5. **No user text in code:** everything a person reads is in `locales/` (en, tr).

## The build ladder for "type `agora` and it works" (ADR-0062)

Each rung ships alone, is usable on its own, and has its own tests. Do not start a rung before the one above is merged.

| Rung | What a person can do afterwards | Needs |
| --- | --- | --- |
| **0 (built)** | start a hub and a node by hand; use any interface; agents survive any interface | — |
| **1 front door (built)** | type `agora` on a fresh machine: it starts a hub **and** a node here (loopback), detached, and opens the interface signed in | machine.toml, detached start, a lock |
| **2 join (built, as pairing)** | on another machine `agora join` finds the hub (or `agora join ADDRESS`), the person compares the fingerprint and the number, the owner approves: it joins, no CA file, no flags. The join string was never built; pairing replaced it (ADR-0065) | hub pairing |
| **3 honest environment** | tools like `wstack`, `claude`, `codex` are found; a missing one says why | login-shell PATH captured |
| **4 coming back (built)** | after a restart the agents that were running are resumed (asked once, default yes; 8 at a time) | ledger (ADR-0060) |
| **5 autostart (built)** | it all starts when you log in (`agora service`: systemd user unit / LaunchAgent / logon task) | per-OS service |
| **6 care (partly built)** | `agora status` / `down`, logs, restart-on-failure are built; version mismatch hints are not | — |
| parallel | trust without typed commands (ADR-0061), a proper terminal UI (ADR-0063): both built | — |
| pairing (built) | find a hub, compare a number, approve on the hub (ADR-0065, `docs/specs/pairing.md`; `agora pair`, `agora join`); what is next is in `docs/backlog/roadmap.md` | — |
