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
