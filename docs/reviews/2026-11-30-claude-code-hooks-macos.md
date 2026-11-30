# Claude Code's hooks on a real version, macOS (ADR-0118 decision 9)

On 2026-11-30, with the maintainer's OK, the `mac` machine (macOS 27.2.1, Apple M4) ran Claude Code 2.1.332 (npm), the version
ADR-0118 names. The run used the maintainer's own signed-in account, in a scratch git folder under `/Users/Shared`, through a
pseudo-terminal. The hooks were given for that run only with `--settings <file>`, in the `claude_settings_json` shape of decision 9.
Each hook was a small script that appended the event's name and its standard input to a log and printed nothing. Two runs:
- **Auto run:** the account's own permission mode, which on this Mac is `auto`.
- **Default run:** with `--permission-mode default`.

Each run did the same: trust the folder, the prompt `hi`, then "Use the Bash tool to run exactly: touch probe.txt". In the default
run that command's permission question was refused with Esc. Then `/exit`.

## What ran

| Step | Auto run (`permission_mode: auto`) | Default run (`permission_mode: default`) |
|---|---|---|
| start | `SessionStart` (`source: startup`) | `SessionStart` (`source: startup`) |
| `hi` | `UserPromptSubmit`, `Stop` 2 s later | `UserPromptSubmit`, `Stop` 2 s later |
| `touch probe.txt` | `UserPromptSubmit`, `PreToolUse` (Bash), `PostToolUse`, `Stop`: no question, the file was made | `UserPromptSubmit`, `PreToolUse` (Bash), `PermissionRequest` at once, `Notification` with `notification_type: permission_prompt` ("Claude needs your permission") **6 s later** |
| Esc on the question | n/a | nothing: no `Stop`, no `PostToolUse`; the screen reads "Interrupted · What should Claude do instead?" |
| `/exit` | `SessionEnd` (`reason: prompt_input_exit`) | `SessionEnd` (`reason: prompt_input_exit`) |

## Against decision 9

- **The events** `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Notification` and `Stop` all ran, by those
  names. `SessionEnd` and `PermissionRequest` ran too; decision 9 does not use them.
- **The standard input** is one JSON object per event. Every event carries `session_id`, `transcript_path`, `cwd` and
  `hook_event_name`, so `[hooks] session = "session_id"` holds. The others add `prompt_id`, `permission_mode` (not on
  `SessionStart`) and their own fields: `source`, `model`, `prompt`, `tool_name`, `tool_input`, `tool_response`, `duration_ms`,
  `stop_hook_active`, `last_assistant_message`, `notification_type`, `message` and `reason`. A newer field `scratchpad_dir` is on
  every event.
- **The matcher** `permission_prompt` on `Notification` matched the permission question. A second entry with an empty matcher
  ran for the same notification as well.
- **The command** in a hook entry is a command line, run with its arguments (`<script> <event> [<matcher>]` worked as written).
  Each hook's output was empty and Claude Code went on as usual. The person's own settings still applied alongside the `--settings`
  file.
- **No `Stop` after an interrupted turn**, now seen rather than read: decision 4 already covers it. A hook's `blocked` holds until
  input reaches the terminal and the screen then reads something other than blocked; Esc is that input.

## Open for the manifest (not decided here)

- **`blocked` comes late through `Notification`.** The question is on screen and `PermissionRequest` has run 6 s before the
  `permission_prompt` notification arrives. A screen rule sees it first either way. Mapping `PermissionRequest` to `blocked` would
  be immediate. A `PermissionRequest` hook can also answer the question, though; Agora's report command prints nothing and exits 0,
  so it decides nothing. That is a change to decision 9's list, so it is for the maintainer, through agent-113.
- **Windows** (how a hook command is run there, and its quoting) is still unchecked: no hooks file on Windows until then.
- **Not checked here:** `--bare` (no hooks) and a confined agent reading its hooks file.
