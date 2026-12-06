# Codex's hooks on macOS, with `PostToolUse` (ADR-0118, 2026-12-06)

On 2026-12-06, mac (Apple M4, macOS 27.2.1) ran codex-cli 0.174.0, the person's installed build, with no account and no login.
Codex was pointed at a fake model endpoint on loopback: a small server for the Responses API that streams one function call, then one
message. Everything ran under a scratch `HOME` and `CODEX_HOME`, so the person's `~/.codex` was not read or written. The run used a
scratch git folder in a pseudo-terminal (120×40) with `-a on-request -s workspace-write`. Its arguments were **the shipped
`codex.toml` hooks**, one `-c hooks.<Event>=[…]` per event, as the node builds them
(`'<agora>' agent report --state … --event '…' --session-from 'session_id'`, `timeout=5`). `<agora>` was a fake program that logged
its arguments and standard input, printed nothing and exited 0.

This closes the part the [Linux login run](2026-12-04-codex-hooks-real-login.md) left open: `PostToolUse` (no tool ran to completion
there) and a run on macOS. It is not a login run. How Codex reaches its model is the only part a login changes. Hooks run in the
session around the turn, so a login would not change what is below; this note cannot prove that.

## What ran

The first start asked "Trust this folder?", then "**Hooks need review** · 6 hooks are new or changed", the six shipped events.
"Trust all and continue" ran them from then on.

| Turn | Hooks, in order (state the command reports) |
|---|---|
| `touch probe1.txt` inside the folder, no question | `UserPromptSubmit` (working), `PreToolUse` (working), `PostToolUse` (working), `Stop` (idle), within 0.13 s |
| a command asking for more access (`sandbox_permissions: require_escalated`), approved with `y` | `UserPromptSubmit`, `PreToolUse`, `PermissionRequest` (blocked) 0.04 s after the prompt; `PostToolUse` and `Stop` right after the `y`; the file was written |
| the same, refused with Esc | `UserPromptSubmit`, `PreToolUse`, `PermissionRequest` (blocked), then `Interrupt` (idle) at the Esc; no `PostToolUse`, no `Stop` |

All six names in `codex.toml` ran on 0.174.0, so none of them is a name Codex ignores without an error. Each hook's standard input
named `session_id`, `turn_id`, `transcript_path`, `cwd`, `hook_event_name`, `model` and `permission_mode` (`default`). Beyond those:

- `UserPromptSubmit`: `prompt`.
- `PreToolUse`: `tool_name: Bash`, `tool_input.command`, `tool_use_id`.
- `PermissionRequest`: `tool_name`, `tool_input.command`, `tool_input.description`.
- `PostToolUse`: `tool_name`, `tool_input.command`, `tool_response` (the command's output, empty here), `tool_use_id`.
- `Stop`: `stop_hook_active: false`, `last_assistant_message`.

## Findings

- **`PostToolUse` works on macOS**, as the manifest expects (working). After an approved question it is the first hook after
  `PermissionRequest`. No hook marks the approval itself, so a long approved command would hold the hook's `blocked` until it ends.
  [ADR-0118](../adr/0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) decision 4 already covers that interval: a hook's `blocked` gives way
  once input was written to the terminal (the `y`) and the screen then reads something other than blocked.
- A refused question ends with `Interrupt`, as on Linux.
- Nothing differs from the Linux run in the order, the keys or the review dialog. The shipped arguments need no change for macOS.

## Not checked

- A run with a login on macOS or Windows. Per the reasoning above, the hooks would be the same.
- A confined agent's hooks (Seatbelt on macOS) reporting to a real node.
- `PreCompact`/`PostCompact`, subagents.

The kit (the fake endpoint, the fake `agora` and the pseudo-terminal driver) was a scratch kit and is not in the repository. To repeat
it, use a `CODEX_HOME` whose `config.toml` sets `model_provider` to a `[model_providers.<name>]` with `base_url =
"http://127.0.0.1:<port>/v1"` and `wire_api = "responses"`. The endpoint answers `POST /v1/responses` with the streamed events
`response.created`, `response.output_item.done` (a `function_call` naming one of the request's tools, here `exec_command` with
`cmd`), and `response.completed`.
