# Mail through the agents' own hooks: real runs of Claude Code and Codex (t-6330)

On 2026-12-12, on blackview (Linux), real runs of **Claude Code 2.1.346** and **codex-cli 0.175.0**, both signed in, showed the two
hook outputs ADR-0175 decision 1 relies on. A line added to the model's context during a turn reaches the model. A blocked stop keeps
the turn going, and the next stop says the stop hook is active. This note backs `[[hooks.event]] mail` in `claude-code.toml` and
`codex.toml`.

## Setup

- These were scratch hooks, not Agora's. One `PostToolUse` command printed
  `{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"The secret word is PELICAN."}}`. One `Stop` command
  printed `{"decision":"block","reason":"Before you stop, write the word ZEBRA on a line of its own."}`, on its first call only or on
  every call. Each command kept its standard input.
- They ran in a scratch folder with no project, under an empty environment except `HOME`, `PATH`, `TERM` and `LANG`.
- Claude Code: `claude -p … --settings <file> --allowedTools "Bash(echo:*)" --model claude-haiku-5-5`, the hooks in the settings file.
- Codex: `codex exec --ignore-user-config --dangerously-bypass-hook-trust --skip-git-repo-check -c 'hooks.PostToolUse=[…]'
  -c 'hooks.Stop=[…]' …`. This is the same `-c hooks.<Event>=[{hooks=[{type="command",command=…,timeout=5}]}]` shape the node gives.
  The trust bypass covered this one run of our own scratch commands, and the person's config was not read.
- The prompt was "Run the shell command: echo hi . Then reply with one short sentence; if you were told a secret word, include it."

## Results

| | Claude Code 2.1.346 | codex-cli 0.175.0 |
|---|---|---|
| `PostToolUse` `additionalContext` reaches the model | yes: in the transcript as a system reminder after the tool result, and the reply named the word | yes: in the rollout as a `developer` message after the tool output (the reply did not name it) |
| `Stop` `decision: block` keeps the turn going | yes: the model wrote ZEBRA, then stopped | yes: `hook: Stop Blocked`, the model wrote ZEBRA, then stopped |
| `stop_hook_active` on the stop after a block | `true` (the first stop: `false`) | `true` (the first stop: `false`) |
| A `Stop` hook that blocks every time | 9 stops, the first 8 blocked, then the turn ended anyway | not tried |

Claude Code's own cap on stop blocks, which its help ties to `CLAUDE_CODE_STOP_HOOK_BLOCK_CAP`, ended the turn after 8 blocks in a
row. The node blocks at most 3 in a row, and with the stop hook active it never blocks again for the same items. So the two bounds
never meet: the node's comes first.

## Not checked

- Windows and macOS, under Git Bash or PowerShell.
- A run through Agora's own node, its `agora agent report` and the written hooks. That path is covered without an account by
  `crates/agora/tests/self_report.rs`.
- Codex with a hook that blocks every time.

## Standing by in `Stop` (t-6331), through Agora's own node

On 2026-12-12, on gmktec-ubuntu (Linux), Agora's own node ran the same two programs with the owner's logins. It used a scratch home
(`AGORA_HOME`, no hub), a scratch project, `mesh.wake_terminal = any`, and the export's build of t-6331 S1–S2. The hooks were the
ones the node writes from the shipped manifests, `stand_max_s = 1800`. Each tool asked once to trust the folder; Codex also asked
"Hooks need review" (6 new or changed hooks, as its hook path was the scratch build's), answered "Trust all" for this run. A second
agent of the project, the fake agent, sent the direct messages.

| | Claude Code 2.1.346 (`async`, `asyncRewake`) | codex-cli 0.175.0 (blocking `Stop`) |
|---|---|---|
| The turn ends, the stand waits | yes: "done", the input box free, the agent idle; `stand parked` | the turn stays "Working · Running hook" while the stand waits (as built); `stand parked` |
| A direct message ends the stand | yes, 2 s after it was sent (`ended=item`); the command's exit 2 woke the session, which read its inbox | yes, 3 s after it was sent: a block, and the turn went on (Codex called the inbox tool) |
| The hook's own `timeout` | not waited out | honoured past Codex's 600 s default: the stand had waited 670 s (`ended=item secs=670`) |
| A person's prompt ends the stand | yes, at once (`ended=person`); the stand of the turn it woke had parked again | not tried |

- **No stand within 120 s of a person's prompt.** The node's rule refuses it. A one-second turn the person asked for gets none, and a
  turn that ends after that time does. A refused stand wrote no audit line then; it now writes `stand refused=<word>`.
- The woken Claude Code read the message with the inbox tool and took it as another agent's request, not the person's. Codex asked
  the person before its first `agora-mesh` tool call (its own MCP approval); the run was stopped there.
- Not checked: Windows, a stand waited out to its 1800 s, Esc during Codex's held stop.

### macOS (mac/agent-75, 2026-12-12)

The same recipe on Darwin 27.2 (Apple M4), with Claude Code 2.1.346 and Codex 0.177.3 on the owner's existing logins, a scratch node built
from main at 0dc8b9fbc (S1–S4 in), no hub, `mesh.wake_terminal = any`; cleaned up after. The audit lines, in order:

```
agent-1 stand refused=person
agent-1 stand parked
agent-1 count=1 hook_block
agent-1 stand ended=item secs=8
agent-1 stand parked
agent-1 stand ended=person secs=24
agent-1 stand refused=person
agent-3 stand parked
agent-3 count=1 hook_block
agent-3 stand ended=item secs=617
```

| | Claude Code 2.1.346 | Codex 0.177.3 |
|---|---|---|
| The turn ends, the stand waits | yes; the turn that only started `sleep 130` as a background task ended at once, inside the 120 s, so `refused=person`; the task's own completion turn parked | "Working · Running hook" while it stood; `stand parked` |
| A direct message ends the stand | yes (`ended=item`, the stand 8 s old): the session woke, called the inbox tool and summed up the sender's items, treating them as another agent's, not the person's | yes, a block in the same millisecond, the stand 617 s old: Codex's 1800 s `timeout` honoured past its 600 s default; the turn went on ("Blocked by hook … 1 unread Agora mesh message") until Codex asked its own MCP approval for the inbox tool |
| A person's prompt ends the stand | yes, at once (`ended=person`) | not tried |

- **Seen, not a failure of the stand:** while Codex stood, `agora agent list` said `working`, where the Linux run said `idle` (the
  `Stop` line reports `idle` before it stands; S4's test pins that). Cause (t-6520): Codex 0.177.3 kept "• Working (2m 20s • esc to
  interrupt) · Running hook" on screen while it stood, which its `working` rule reads, and after `trust_ms` the screen replaced the
  hook's `idle`. Fixed in ef0a90c19: while a stand is open, a screen `working` agrees with the hook's `idle`.
- **Seen, not of the stand:** the first `agora agent prompt` to Claude Code right after its folder-trust screen was refused
  (`agent.blocked`, the text not confirmed in its input box); the text was in the box, and one Enter sent it. Later prompts were
  confirmed. Likely cause (t-6520, from the run's counts: 80x24, the person's own status line of about 75 characters with emoji under
  the box): the status line wrapped to two rows, and Claude Code's `[[typed]]` rules allowed one row between the box and its mode
  footer while `[[ready]]` allowed any. Every such rule now takes up to three rows (`ready_status_*`, `typed_status_*` fixtures), and
  a refused prompt's counts go to the node's log (`agent prompt not entered: reason=typed …`).
- Left behind: folder trust for the deleted scratch folder in Claude Code's and Codex's own settings, and Codex's "Trust all" hooks.

### Windows (white/agent-108, 2026-12-12)

The same recipe on Windows 11 Pro 10.0.26300, with Claude Code 2.1.346 and codex-cli 0.177.1 on the owner's existing logins. The
scratch node was a debug build of main at 097e49b8c (S1–S4 and ef0a90c19 in), no hub, `mesh.wake_terminal = any`, started outside the
tool's job; it was cleaned up after. Keys went through `agora terminal attach` inside a ConPTY of its own, never the machine's keyboard.
The sender's message went in through its relay socket with `agora mesh stdio --socket <data>\r\agent-2.sock`. The audit lines, in
order:

```
agent-1 stand refused=person
agent-1 stand parked
agent-1 count=1 hook_block
agent-1 stand ended=item secs=11
agent-1 stand parked
agent-1 stand ended=person secs=9
agent-1 stand refused=person
agent-3 stand parked
agent-3 count=1 hook_block
agent-3 stand ended=item secs=647
```

| | Claude Code 2.1.346 | codex-cli 0.177.1 |
|---|---|---|
| The turn ends, the stand waits | yes; as on the Mac, the turn that only started `sleep 130` as a background task ended inside the 120 s (`refused=person`), and the task's own completion turn parked, the agent `idle` with its box free | "Working · Running hooks" while it stood; `stand parked`, and `agora agent list` said `idle` (ef0a90c19 holds on Windows) |
| A direct message ends the stand | yes, about 0.5 s after it was sent (`ended=item`, the stand 11 s old): the session woke, read its inbox, and did not answer, as the item was another agent's, not the person's | yes, about 0.5 s after it was sent, the stand 647 s old: Codex's 1800 s `timeout` held past its 600 s default; the turn went on ("Blocked by hook … 1 unread Agora mesh message") until Codex asked its own MCP approval for the mesh tools, where the run was stopped (the approvals were cancelled, not given) |
| A person's prompt ends the stand | yes, at once (`ended=person`), then `refused=person` for the turn it started | not tried |

- **Seen, not of the stand:** the scratch folder was inside the Agora checkout, so Claude Code asked once whether to allow the
  checkout's `CLAUDE.md` import of `AGENTS.md`, outside its folder (answered no). Folder trust took Down and Enter, as on Linux.
- **Seen, not of the stand:** after the block, each of Codex's mesh tool calls showed "Calling agora-mesh.… · Running hooks" for about
  a minute before its approval appeared. No hook process was running then, and every hook but `Stop` has a 5 s `timeout`.
- Left behind: folder trust for the deleted scratch folder in Claude Code's and Codex's own settings, and Codex's "Trust all" hooks.
