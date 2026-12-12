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
- Not checked: Windows and macOS, a stand waited out to its 1800 s, Esc during Codex's held stop.
