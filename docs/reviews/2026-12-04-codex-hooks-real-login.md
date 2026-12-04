# Codex's hooks with a real login, Linux (ADR-0118 decision 9, K23)

On 2026-12-04, blackview (Linux x86_64) ran codex-cli 0.172.0 (the standalone musl build) with the maintainer's existing login, as
the K-list accepted on 2026-12-03 (K23). The auth file was not read, copied or logged. The run used a scratch git folder in a
pseudo-terminal (120×40), the model's reasoning set to low, and two prompts: a few tokens. It follows the run without a login
([2026-12-03](2026-12-03-codex-hooks-linux.md)), which stopped at the sign-in screen.

Each hook was a small script that appended its arguments and its standard input to a log, printed nothing and exited 0. The hooks
were given for the run only, with `-c`, in the shape the earlier note read from the binary:

```
codex -c 'hooks.SessionStart=[{hooks=[{type="command",command="<hook> SessionStart"}]}]' … (one per event below) \
      -c 'notify=["<hook>","notify"]' -c 'model_reasoning_effort="low"' -a on-request -s read-only
```

The events were `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `Stop` and
`Interrupt`. Each prompt was typed at the input box: "Reply with only the word ok.", then "Run exactly this shell command in this
folder: touch probe.txt". The second prompt's approval question was refused with Esc, then `/quit`.

The person's `~/.codex/config.toml` was copied aside before the run. Trusting the folder and the hooks wrote entries into it. It was
put back byte for byte afterwards (the same SHA-256), after a check that the only differences were those entries.

## The review dialog

- **First start:** after "Trust this folder?" (read as blocked, `trust_prompt`), Codex showed "**Hooks need review** · 8 hooks are new
  or changed · Hooks can run outside the sandbox after you trust them", with 1. Review hooks, 2. Trust all and continue, 3. Continue
  without trusting (hooks won't run). Agora reads it as blocked (`hook_review_menu`).
  - **The review list** (option 1): a table of events with Installed, Active and Review counts. Agora reads it as blocked
    (`hook_review`).
  - **One hook's details:** Event, Source "Session flags - /<session-flags>/config.toml", Command, Mode "Sync", Timeout "600s" and
    Trust "New hook - review required". Agora reads this screen as **idle** (`prompt_box`, from the `›` of the selected row): a gap.
    `t` on the list trusts all of them.
- **What trusting writes:** one entry per hook in the person's `config.toml`, keyed by source, event and position, with a hash of
  the hook's content:

  ```toml
  [hooks.state."/<session-flags>/config.toml:pre_tool_use:0:0"]
  trusted_hash = "sha256:…"
  ```

  The person's own `~/.codex/hooks.json` hook is kept the same way (`/home/<user>/.codex/hooks.json:session_start:0:0`). So a hook given
  with `-c` is keyed by "session flags" plus the event and its place, not by the session, the folder or the agent.
- **Started again with the same hooks:** no dialog. The trust was kept, and it was still kept across a Codex update from 0.172.0 to
  0.174.0 (below).
- **Started again with one hook's command changed** (an extra argument on `PreToolUse`): "Hooks need review · **1 hook is new or
  changed**". Esc skipped it ("Continue without trusting"); that hook would not run.

So a hook with a command that is the same for every agent and every start is reviewed **once per machine** (once per person's Codex
config). A command that names anything per agent (a socket path, an agent id) would meet the dialog at every new agent. Agora's
Claude Code hook commands already have that shape: `'<agora>' agent report --state … --event … --session-from 'session_id'`. The
socket and the token come from the environment, so the command line is identical for every agent. It changes only when Agora's
program path changes.

## What ran, in order

| When | Hook | Standard input (keys; values left out) |
|---|---|---|
| first prompt submitted | `SessionStart` (`source: startup`) | `session_id`, `transcript_path`, `cwd`, `hook_event_name`, `model`, `permission_mode`, `source` |
| same moment | `UserPromptSubmit` | the above (no `source`), `turn_id`, `prompt` |
| reply finished (1 s) | `Stop` | `turn_id`, `stop_hook_active`, `last_assistant_message` |
| right after | `notify` (one argument, JSON) | `type: agent-turn-complete`, `thread-id`, `turn-id`, `cwd`, `client: codex-tui`, `input-messages`, `last-assistant-message` |
| 1 s later | `notify` again, for **another thread** | the same keys; the thread was Codex's own title request ("Generate a concise, single-line task title…") |
| command about to run | `PreToolUse` | `tool_name: Bash`, `tool_use_id`, `tool_input.command` |
| 0.1 s later, as the question appeared | `PermissionRequest` | `tool_name`, `tool_input.command`, `tool_input.description` |
| Esc on the question | `Interrupt` | `turn_id` (no `Stop`, no `PostToolUse`) |
| `/quit` | `SessionEnd` | `reason: other` |

Findings:
- **`SessionStart` runs late.** It did not run when the session started (10:26:07) but when the first prompt was submitted (10:26:47).
  A start that is quit with no prompt runs only `SessionEnd`, with a session id no other hook named.
- **Every hook names `session_id`**, the same as the transcript file's name, so ADR-0118 decision 6's session rule can be applied.
  `notify` names `thread-id` instead: the same id for the agent's own turn, and another id for Codex's title request. Agora must drop a
  `notify` whose `thread-id` is not the agent's session, or it would read a turn of its own twice.
- **"Needs you" is `PermissionRequest`**, at once, as for Claude Code (decision 9's amendment). Codex has no `Notification` event.
- **A refused question ends with `Interrupt`, not `Stop`.** Unlike Claude Code, the interrupted turn is announced, so `Interrupt` → idle
  closes the case decision 4 handles with the screen.
- The screen rules agree: the approval question ("Would you like to run the following command?") is blocked (`permission_prompt`),
  the answered and refused screens idle (`prompt_box`).

## Seen by accident: Codex's update menu

On the second start, Codex 0.172.0 first showed "Update available · 0.172.0 → 0.174.0" with 1. Update now, 2. Skip, 3. Skip until next
version. The driver's next keys (meant for the input box) ended with Enter, which chose "Update now". Codex ran its own installer
(`curl -fsSL https://chatgpt.com/codex/install.sh`), installed 0.174.0 beside 0.172.0 under `~/.codex/packages/standalone/releases/`,
and pointed `current` at it. The repeat starts above ran on 0.174.0. Agora reads that update menu as **idle** (`prompt_box`), while it
waits for the person: a second gap, with the same cause as the hook details screen.

## For the manifest (not decided here)

- A `codex.toml` `[hooks]` section, in the format the run used (`-c 'hooks.<Event>=[…]'`, one override per event): `SessionStart`
  → idle, `UserPromptSubmit`, `PreToolUse` and `PostToolUse` → working, `PermissionRequest` → blocked, `Stop` and `Interrupt` → idle.
  The command line must be byte-identical for every agent. `notify` is not needed, because `Stop` comes first and carries
  `session_id`.
- The person reviews Agora's hooks once in Codex's own dialog (Agora never writes `hooks.state` for them). Until then a new agent
  waits at "Hooks need review", read as blocked. Whether that one-time question is acceptable is the open question of ADR-0118
  ("Keep Codex hooks disabled while their startup waits at the review dialog").
- Screen rules for the hook details screen and the update menu, both waiting for the person: added the same day
  (`hook_review_detail` and `update_prompt` in `codex.toml`, with the captured `hook_review_detail.screen` and `update_menu.screen`).
- Not checked: macOS and Windows, `PostToolUse` (no tool ran to completion), `PreCompact`/`PostCompact`, subagents, and a confined
  agent reading its hooks.
