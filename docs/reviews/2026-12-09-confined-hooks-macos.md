# Confined Claude Code and Codex hooks on macOS (t-5231)

On 2026-12-09, macOS 27.2.1 (arm64) ran Claude Code 2.1.337 and Codex 0.175.0 through a throwaway node under `sandbox = worktree`.
The node recorded `worktree` for both runs. The harness used an isolated workspace, user directory, node data and a loopback fake
model endpoint. The fixture supplied its own dummy API value and had no signed-in account. Its local policy allowed the two
scratch paths used for agent configuration and temporary files. No product confinement rules changed.

The installed release first showed `AgentStateChanged.reported = true` for both agents. To count all hooks, including consecutive
reports of the same state, a disposable source export at `aea594aea` recorded each report command's event and state and whether
the node returned a JSON-RPC result. The commands still used the node-generated arguments and the real per-agent socket. The
trace excluded tokens, session IDs, prompts and payloads. The instrumentation stayed in the disposable export.

## Accepted reports

| Hook | Claude Code | Codex |
| --- | --- | --- |
| `SessionStart` | `idle` ×1 | |
| `UserPromptSubmit` | `working` ×2 | `working` ×2 |
| `PreToolUse` | `working` ×2 | `working` ×2 |
| `PermissionRequest` | `blocked` ×1 | `blocked` ×1 |
| `Notification` (`permission_prompt`) | `blocked` ×1 | |
| `PostToolUse` | `working` ×1 | `working` ×1 |
| `Stop` | `idle` ×1 | `idle` ×1 |
| `Interrupt` | | `idle` ×1 |

All 13 names declared by the two manifests were observed with the configured state. The ordinary tool ran a harmless `printf`.
The second turn opened a permission prompt in each CLI. Claude Code's prompt stayed open long enough for `Notification`, then
both requests were canceled. The requested fixture file was absent afterward. The node spool showed a reported `blocked` for
both agents and a reported `idle` for Codex after cancellation.

The accepted receipt trace SHA-256 was `6d650ac636f2cec6f8f1e37ee35675f9c42f52ba7b266a4ed80ab1b0e49ac855`. The scratch agents,
node and model server were stopped after collection.

## Scope

The run covers [ADR-0118](../adr/0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md)'s hook delivery in
macOS worktree confinement. It used the manifest and engine at `aea594aea`. Later changes for Windows hook-shell selection and
the Claude Code credential descriptor did not change the hook names or states in the manifests. The run did not use a provider
login, Windows confinement or the offline confinement profile.
