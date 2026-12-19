# Glossary

Use these terms exactly in code, docs, and protocol. The UI uses plain-language equivalents defined in
`ux/visual-language.md` (for example node → "Machine", approval → "Needs your OK").

> **Name (ADR-0188, 2026-12-17).** The product is **Agora Wing**; it was called Agora. In the UI a node becomes a **wing** ("Wing" replaces "Machine" at the
> flip, stage S2 and S4 of the rename plan; Turkish *kanat*). The terms below stay the internal words in code, protocol and schema.

| Term | Meaning |
| --- | --- |
| **Hub** | Central service. Aggregates nodes, owns identity, routing, event store, approvals, and mesh broker. Serves the web client. |
| **Node** | Daemon on one machine. Owns terminals, agent processes, files, and git operations on that machine. |
| **Client** | A user interface connected to the hub: web, desktop (Tauri), TUI, or CLI. |
| **Project** | A logical group of sessions/checkouts across machines; optional portable `project_id`, otherwise Git remote + root commit; a repository that moved keeps its project (ADR-0189). A standalone folder can stay node-local. |
| **Projects** | The window's place for projects: the list of them and, for the chosen one, its tasks, team, flow and settings (ADR-0024 Amendment C; it replaces the place once called Board, whose columns are now a project's **Tasks**). Turkish: **Projeler**. |
| **Checkout** | A project's working copy on a specific node. |
| **Workspace** | A canonical working directory on one node, selected by the owner. May be shared, a subdirectory, non-Git, or an explicitly created worktree. |
| **Worktree** | An optional isolated Git working copy/branch created by the node on explicit request. |
| **Agent** | A running AI coding agent instance attached to a project, on one node, in a selected workspace. |
| **Agent kind** | The type of agent (claude-code, codex, wrongstack, gemini-cli, ...), defined by a manifest or adapter. |
| **Terminal** | A PTY-backed process on a node (an agent in PTY mode, a shell, a server, a test runner). |
| **Session** | An agent's own conversation identity, used for resume. |
| **Agent state** | `working`, `blocked`, `idle`, `done`, `unknown`. `done` = finished and not yet seen. |
| **Integration level** | How deeply an agent kind is integrated: L0 generic, L1 manifest, L2 ACP, L3 adapter process. |
| **Manifest** | Declarative TOML describing an agent kind: detection, hooks, resume, MCP injection. |
| **Ready agent** | A preset (ADR-0096): agent kinds in order, a folder rule, launch settings and a first message; started through the ordinary start. Shown to people as **Helper**. Not to be confused with a helper of ADR-0057 (an agent another agent started, shown as "Started by <agent>"). |
| **Adapter** | An external process (any language) that speaks the adapter protocol for an agent kind (L3). |
| **Mesh** | The agent-to-agent coordination layer: messages, channels, task board, file leases, handoff. |
| **Lease** | A time-limited claim by one agent on a file or path, enforced by the node. |
| **Approval** | A permission request from an agent (run command, write file) routed to the central queue. |
| **Capability** | A named feature advertised during handshake; the other side enables behavior only if present. |
| **Event** | An immutable fact emitted by a node or hub; the hub's state is derived from events. |
| **Price catalog** | Model metadata and per-token prices from models.dev, cached by the hub, with local overrides (ADR-0021). |
| **Quota profile** | Versioned data describing a subscription plan's usage windows and limits, with sources and confidence. |
| **Direct path** | A client ↔ node connection for terminal and file streams, brokered by the hub, bypassing relay (ADR-0023). |
| **Predictive echo** | Client-side display of typed characters before the remote echo arrives, reconciled when it does. |
| **Budget** | A measured performance requirement with a benchmark scenario (ADR-0022). |
